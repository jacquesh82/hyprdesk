//! Profils de comportement (MLG-647) : hyprdesk, macOS, Windows 11.
//!
//! Un profil est un jeu de préréglages que l'on retouche, comme les styles
//! de fenêtres de hyprdesk : raccourcis, vue par défaut, disposition. Les
//! valeurs en vigueur restent à leur place dans [`Settings`] ; changer de
//! profil range celles du profil quitté et reprend celles de l'autre.
//! « Rétablir » rend les préréglages du profil en cours.
//!
//! Des réglages d'avant les profils sont donc des retouches du profil
//! hyprdesk : rien ne change à la mise à jour.
//!
//! « Comme le bureau » (MLG-648) prend le profil de fenêtres que hyprdesk
//! publie, et change avec lui.

use crate::{
    config::Settings,
    keymap::Keymap,
    layout::{Block, Edge, Layout},
    model::Mode,
};
use hyprdesk_theme_client::desktop::Preferences;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Profile {
    #[default]
    Hyprdesk,
    Macos,
    Windows,
}

impl Profile {
    pub const ALL: [Self; 3] = [Self::Hyprdesk, Self::Macos, Self::Windows];

    /// Nom affiché (noms propres, non traduits).
    pub fn label(self) -> &'static str {
        match self {
            Self::Hyprdesk => "hyprdesk",
            Self::Macos => "macOS",
            Self::Windows => "Windows 11",
        }
    }

    /// Profil du bureau, d'après le profil de fenêtres publié ; celui de
    /// hyprdesk s'il n'y en a pas, ou s'il est inconnu ici.
    pub fn of_desktop(desktop: Option<&Preferences>) -> Self {
        match desktop.and_then(|d| d.window_profile.as_deref()) {
            Some("macos") => Self::Macos,
            Some("windows") => Self::Windows,
            _ => Self::Hyprdesk,
        }
    }

    pub fn preset(self) -> Prefs {
        let (keymap, default_mode) = match self {
            Self::Hyprdesk => (Keymap::Hyprfiles, Mode::Icons),
            Self::Macos => (Keymap::Finder, Mode::Icons),
            Self::Windows => (Keymap::Explorer, Mode::List),
        };
        let mut layout = Layout::default();
        if self == Self::Windows {
            // La barre d'adresse sous les outils, la ligne d'état en bas.
            layout.top = vec![Block::Toolbar, Block::Footer];
            layout.bottom = vec![Block::Status];
        }
        Prefs {
            keymap,
            default_mode,
            layout,
        }
    }
}

/// Ce qu'un profil pose.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Prefs {
    pub keymap: Keymap,
    pub default_mode: Mode,
    pub layout: Layout,
}

impl Prefs {
    /// La barre de chemin est en haut de la fenêtre.
    pub fn path_on_top(&self) -> bool {
        matches!(self.layout.find(Block::Footer), Some((Edge::Top, _)))
    }
}

/// Retouches des profils qui ne sont pas en vigueur.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Kept {
    #[serde(skip_serializing_if = "Option::is_none")]
    hyprdesk: Option<Prefs>,
    #[serde(skip_serializing_if = "Option::is_none")]
    macos: Option<Prefs>,
    #[serde(skip_serializing_if = "Option::is_none")]
    windows: Option<Prefs>,
}

impl Kept {
    fn slot(&mut self, profile: Profile) -> &mut Option<Prefs> {
        match profile {
            Profile::Hyprdesk => &mut self.hyprdesk,
            Profile::Macos => &mut self.macos,
            Profile::Windows => &mut self.windows,
        }
    }

    fn get(&self, profile: Profile) -> Option<&Prefs> {
        match profile {
            Profile::Hyprdesk => self.hyprdesk.as_ref(),
            Profile::Macos => self.macos.as_ref(),
            Profile::Windows => self.windows.as_ref(),
        }
    }

    /// Dispositions lues d'un fichier, remises d'aplomb.
    pub fn normalize(&mut self) {
        for profile in Profile::ALL {
            if let Some(prefs) = self.slot(profile) {
                prefs.layout.normalize();
            }
        }
    }
}

impl Settings {
    /// Ce que `profile` pose, retouches comprises.
    pub fn behavior_prefs(&self, profile: Profile) -> Prefs {
        if profile == self.behavior {
            Prefs {
                keymap: self.keymap,
                default_mode: self.default_mode,
                layout: self.layout.clone(),
            }
        } else {
            let kept = self.behavior_kept.get(profile);
            kept.cloned().unwrap_or_else(|| profile.preset())
        }
    }

    pub fn behavior_edited(&self, profile: Profile) -> bool {
        self.behavior_prefs(profile) != profile.preset()
    }

    fn apply_behavior(&mut self, prefs: Prefs) {
        self.keymap = prefs.keymap;
        self.default_mode = prefs.default_mode;
        self.layout = prefs.layout;
    }

    /// Passe à `profile` ; faux s'il est déjà en vigueur.
    pub fn switch_behavior(&mut self, profile: Profile) -> bool {
        if profile == self.behavior {
            return false;
        }
        let left = self.behavior;
        // Sans retouche, rien à garder : un préréglage qui change dans une
        // version suivante vaudra aussi pour ce profil.
        let kept = self
            .behavior_edited(left)
            .then(|| self.behavior_prefs(left));
        let next = self.behavior_prefs(profile);
        *self.behavior_kept.slot(left) = kept;
        *self.behavior_kept.slot(profile) = None;
        self.behavior = profile;
        self.apply_behavior(next);
        true
    }

    /// Aligne le profil sur celui du bureau, si c'est le choix fait ; faux si
    /// rien ne change.
    pub fn follow_desktop(&mut self, desktop: Option<&Preferences>) -> bool {
        self.behavior_follows_desktop && self.switch_behavior(Profile::of_desktop(desktop))
    }

    /// Rend les préréglages du profil en vigueur ; faux s'ils y étaient.
    pub fn reset_behavior(&mut self) -> bool {
        let edited = self.behavior_edited(self.behavior);
        self.apply_behavior(self.behavior.preset());
        edited
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_hyprdesk_profile_is_what_a_new_install_has() {
        let settings = Settings::default();
        assert_eq!(settings.behavior, Profile::Hyprdesk);
        assert!(!settings.behavior_edited(Profile::Hyprdesk));
        for profile in Profile::ALL {
            let mut layout = profile.preset().layout;
            layout.normalize();
            assert_eq!(layout, profile.preset().layout, "{profile:?}");
        }
        assert!(Profile::Windows.preset().path_on_top());
        assert!(!Profile::Macos.preset().path_on_top());
    }

    #[test]
    fn settings_from_before_the_profiles_are_edits_of_hyprdesk() {
        let mut settings: Settings =
            serde_json::from_str(r#"{"version":1,"keymap":"nautilus","default_mode":"columns"}"#)
                .unwrap();
        assert_eq!(settings.behavior, Profile::Hyprdesk);
        assert!(settings.behavior_edited(Profile::Hyprdesk));
        assert!(settings.switch_behavior(Profile::Macos));
        assert_eq!(settings.keymap, Keymap::Finder);
        assert!(settings.switch_behavior(Profile::Hyprdesk));
        assert_eq!(settings.keymap, Keymap::Nautilus);
        assert_eq!(settings.default_mode, Mode::Columns);
    }

    #[test]
    fn each_profile_keeps_its_own_edits_through_the_file() {
        let mut settings = Settings::default();
        settings.switch_behavior(Profile::Windows);
        settings.default_mode = Mode::Gallery;
        settings.switch_behavior(Profile::Macos);
        // Un profil sans retouche ne s'écrit pas.
        let json = serde_json::to_value(&settings).unwrap();
        assert!(json["behavior_kept"].get("hyprdesk").is_none());
        let mut settings: Settings = serde_json::from_value(json).unwrap();
        assert!(!settings.behavior_edited(Profile::Macos));
        assert!(settings.behavior_edited(Profile::Windows));
        settings.switch_behavior(Profile::Windows);
        assert_eq!(settings.default_mode, Mode::Gallery);
        assert_eq!(settings.keymap, Keymap::Explorer);
        assert!(!settings.switch_behavior(Profile::Windows));

        assert!(settings.reset_behavior());
        assert_eq!(settings.default_mode, Mode::List);
        assert!(!settings.reset_behavior());
    }

    fn desktop(window_profile: Option<&str>) -> Preferences {
        let mut json = serde_json::json!({
            "schema": 1, "smartui": false, "icon_theme": null, "font": null,
            "text_scale": 1.0, "language": "fr", "terminal": [],
        });
        if let Some(profile) = window_profile {
            json["window_profile"] = profile.into();
        }
        serde_json::from_value(json).unwrap()
    }

    #[test]
    fn the_desktop_gives_its_profile_or_the_hyprdesk_one() {
        for (published, profile) in [
            (Some("hyprland"), Profile::Hyprdesk),
            (Some("macos"), Profile::Macos),
            (Some("windows"), Profile::Windows),
            // hyprdesk plus récent, ou plus ancien.
            (Some("plan9"), Profile::Hyprdesk),
            (None, Profile::Hyprdesk),
        ] {
            assert_eq!(Profile::of_desktop(Some(&desktop(published))), profile);
        }
        assert_eq!(Profile::of_desktop(None), Profile::Hyprdesk);
    }

    #[test]
    fn only_a_new_install_follows_the_desktop() {
        let macos = desktop(Some("macos"));
        let mut new = Settings::default();
        assert!(new.follow_desktop(Some(&macos)));
        assert_eq!(new.keymap, Keymap::Finder);
        assert!(!new.follow_desktop(Some(&macos)));
        // Le choix revient du fichier, avec le profil en vigueur.
        let json = serde_json::to_string(&new).unwrap();
        let mut again: Settings = serde_json::from_str(&json).unwrap();
        assert!(!again.follow_desktop(Some(&macos)));
        assert!(again.follow_desktop(None));
        assert_eq!(again.behavior, Profile::Hyprdesk);

        for before in [
            r#"{"version":1}"#,
            r#"{"version":1,"behavior":"windows","keymap":"explorer"}"#,
        ] {
            let mut existing: Settings = serde_json::from_str(before).unwrap();
            let behavior = existing.behavior;
            assert!(!existing.follow_desktop(Some(&macos)));
            assert_eq!(existing.behavior, behavior);
        }
    }
}
