//! Réglages d'apparence et de comportement.

use super::*;

impl App {
    pub(super) fn prefs_action(
        &mut self,
        id: window::Id,
        browser: &mut Browser,
        action: PrefAction,
    ) -> Task<Message> {
        match action {
            PrefAction::Appearance(value) => {
                self.settings.appearance = value;
                self.refresh_theme();
                self.save_settings(id)
            }
            PrefAction::Behavior(profile) => {
                let mode = self.settings.default_mode;
                if !self.settings.switch_behavior(profile) {
                    return Task::none();
                }
                self.behavior_changed(id, browser, mode)
            }
            PrefAction::BehaviorReset => {
                let mode = self.settings.default_mode;
                if !self.settings.reset_behavior() {
                    return Task::none();
                }
                self.behavior_changed(id, browser, mode)
            }
            PrefAction::DefaultMode(value) => {
                self.settings.default_mode = value;
                self.save_settings(id)
            }
            PrefAction::Keymap(value) => {
                self.settings.keymap = value;
                self.save_settings(id)
            }
            PrefAction::IconSize(value) => {
                self.settings.icon_size = value;
                browser.tab_mut().thumbnail_range = 0..0;
                Task::batch([
                    self.update_thumbnails(id, browser.tab_mut()),
                    self.save_settings(id),
                ])
            }
            PrefAction::TextSize(value) => {
                self.settings.text_size = value;
                self.refresh_theme();
                self.save_settings(id)
            }
            PrefAction::SidebarWidth(value) => {
                self.settings.sidebar_width = value;
                self.save_settings(id)
            }
            PrefAction::InspectorWidth(value) => {
                self.settings.inspector_width = value;
                self.save_settings(id)
            }
            PrefAction::RestoreSession(value) => {
                self.settings.restore_session = value;
                self.save_settings(id)
            }
            PrefAction::PreviewHex(value) => {
                self.settings.preview_hex = value;
                // L'aperçu en place est refait avec le nouveau choix.
                browser.tab_mut().clear_previews();
                let task = self.update_preview(id, browser, false);
                Task::batch([self.save_settings(id), task])
            }
        }
    }

    /// Le profil a changé : la vue de l'onglet suit aussitôt, sous les
    /// Réglages restés ouverts, si sa vue par défaut n'est plus `before`.
    fn behavior_changed(
        &mut self,
        id: window::Id,
        browser: &mut Browser,
        before: Mode,
    ) -> Task<Message> {
        let mode = self.settings.default_mode;
        let view = if mode == before {
            Task::none()
        } else {
            let dialog = browser.dialog.take();
            let task = self.tabs_action(id, browser, TabAction::Mode(mode));
            browser.dialog = dialog;
            task
        };
        Task::batch([self.save_settings(id), view])
    }
}
