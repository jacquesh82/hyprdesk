//! Dialogues : réglages, visite, palette, propriétés, formulaires, Échap.

use super::*;

impl App {
    pub(super) fn panel_action(
        &mut self,
        id: window::Id,
        browser: &mut Browser,
        action: PanelAction,
    ) -> Task<Message> {
        match action {
            PanelAction::Settings => browser.dialog = Some(Dialog::Settings),
            PanelAction::Tour => browser.dialog = Some(Dialog::Tour(0)),
            PanelAction::TourNext => {
                if let Some(Dialog::Tour(step)) = &mut browser.dialog {
                    if *step + 1 < crate::tour::STEPS.len() {
                        *step += 1;
                    } else {
                        return self.action(id, browser, Action::Panel(PanelAction::TourFinish));
                    }
                }
            }
            PanelAction::TourBack => {
                if let Some(Dialog::Tour(step)) = &mut browser.dialog {
                    *step = step.saturating_sub(1);
                }
            }
            PanelAction::TourFinish => {
                if matches!(browser.dialog, Some(Dialog::Tour(_))) {
                    browser.dialog = None;
                    self.settings.tour_seen = true;
                    return self.save_settings(id);
                }
            }

            PanelAction::Jobs => browser.dialog = Some(Dialog::Jobs),
            PanelAction::Palette => {
                browser.dialog = Some(Dialog::Palette(String::new()));
                return focus_input(input_id(id, "palette"));
            }
            PanelAction::PaletteInput(value) => browser.dialog = Some(Dialog::Palette(value)),
            PanelAction::PaletteSubmit => {
                let Some(Dialog::Palette(query)) = browser.dialog.take() else {
                    return Task::none();
                };
                if let Some((_, action)) =
                    palette_actions(self.lang, &self.settings.plugins, &query)
                        .into_iter()
                        .next()
                {
                    return self.action(id, browser, action);
                }
            }
            PanelAction::Properties => {
                // Chaque ouverture part de Général, droits relus.
                browser.info.page = crate::info::Page::General;
                browser.info.paths.clear();
                browser.dialog = Some(Dialog::Properties);
                return self.update_preview(id, browser, true);
            }
            PanelAction::Info(action) => return self.info_action(id, browser, action),
            PanelAction::Form(command) => {
                let value = match command {
                    TextCommand::Rename => {
                        let Some(entry) = browser
                            .tab()
                            .slot()
                            .current()
                            .filter(|entry| entry.trash.is_none())
                        else {
                            return Task::none();
                        };
                        entry.name.to_str().unwrap_or_default().to_owned()
                    }
                    TextCommand::Compress => {
                        let paths = selected_paths(browser);
                        if !self.settings.plugins.archive
                            || paths.is_empty()
                            || local_destination(browser).is_none()
                        {
                            return Task::none();
                        }
                        browser.secret = Default::default();
                        crate::archive::suggested_name(&paths)
                    }
                    _ => String::new(),
                };
                browser.status = None;
                browser.dialog = Some(Dialog::Text { command, value });
                return focus_input(input_id(id, "form"));
            }
            PanelAction::FormInput(value) => {
                if let Some(Dialog::Text { value: input, .. }) = &mut browser.dialog {
                    *input = value;
                }
            }
            PanelAction::SubmitForm => return self.submit_form(id, browser),
            PanelAction::Dismiss => {
                if matches!(browser.dialog, Some(Dialog::Tour(_))) {
                    return self.action(id, browser, Action::Panel(PanelAction::TourFinish));
                }
                // Mode Disposition : Échap lâche le bloc saisi, puis quitte
                // le mode.
                if browser.dialog.is_none()
                    && let Some(arrange) = &mut browser.arrange
                {
                    if arrange.grab.take().is_none() {
                        browser.arrange = None;
                    }
                    return Task::none();
                }
                // Échap ferme d'abord le formulaire du panneau des partitions.
                if let Some(Dialog::Disk(panel)) = &mut browser.dialog
                    && panel.reculer()
                {
                    return Task::none();
                }
                if browser.dialog.take().is_none() {
                    if browser.path_input.take().is_some()
                        || std::mem::take(&mut browser.show_search)
                    {
                        return Task::none();
                    }
                    return self.action(id, browser, Action::Pick(PickAction::ClearSelection));
                }
            }
        }
        Task::none()
    }
}
