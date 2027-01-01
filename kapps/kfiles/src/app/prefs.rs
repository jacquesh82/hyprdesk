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
                let followed = std::mem::take(&mut self.settings.behavior_follows_desktop);
                if !self.settings.switch_behavior(profile) && !followed {
                    return Task::none();
                }
                self.behavior_changed(id, browser, mode)
            }
            PrefAction::BehaviorDesktop => {
                let mode = self.settings.default_mode;
                if std::mem::replace(&mut self.settings.behavior_follows_desktop, true) {
                    return Task::none();
                }
                self.settings
                    .follow_desktop(self.desktop.preferences.as_ref());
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
                self.resize_views(id, browser, value, self.settings.row_size)
            }
            PrefAction::RowSize(value) => {
                self.resize_views(id, browser, self.settings.icon_size, value)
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
            PrefAction::RememberViews(value) => {
                self.settings.remember_views = value;
                // Sans mémoire, une seule taille pour tous les dossiers.
                let sizes = if value {
                    Task::none()
                } else {
                    self.release_sizes(id, browser)
                };
                Task::batch([self.save_settings(id), sizes])
            }
            PrefAction::ForgetViews => self.forget_views(id, browser),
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
    /// Réglages restés ouverts, si sa vue par défaut n'est plus `before` ; pas
    /// celle qu'on a choisie pour ce dossier.
    fn behavior_changed(
        &mut self,
        id: window::Id,
        browser: &mut Browser,
        before: Mode,
    ) -> Task<Message> {
        let view = if self.settings.default_mode == before || self.mode_kept(browser.tab()) {
            Task::none()
        } else {
            self.show_default_view(id, browser)
        };
        Task::batch([self.save_settings(id), view])
    }

    /// Met l'onglet dans la vue par défaut, sans fermer le dialogue ouvert.
    fn show_default_view(&mut self, id: window::Id, browser: &mut Browser) -> Task<Message> {
        self.set_mode(id, browser, self.settings.default_mode)
    }

    /// Le bureau a publié ses préférences : « Comme le bureau » suit son
    /// profil (MLG-648). Les onglets montrés dans la vue par défaut quittée
    /// passent à la nouvelle ; une vue choisie reste, et un dialogue Ouvrir
    /// ou Enregistrer en cours n'est pas dérangé. Rien n'est écrit : le
    /// profil se retrouve au démarrage suivant.
    pub(super) fn follow_desktop(&mut self) -> Task<Message> {
        let before = self.settings.default_mode;
        if !self
            .settings
            .follow_desktop(self.desktop.preferences.as_ref())
            || self.settings.default_mode == before
        {
            return Task::none();
        }
        let windows: Vec<_> = self
            .browsers
            .iter()
            .filter(|(_, b)| {
                b.chooser.is_none() && b.tab().mode == before && !self.mode_kept(b.tab())
            })
            .map(|(id, _)| *id)
            .collect();
        Task::batch(
            windows
                .into_iter()
                .map(|id| self.with_browser(id, |app, browser| app.show_default_view(id, browser))),
        )
    }
}
