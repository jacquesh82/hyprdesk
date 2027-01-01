//! Extensions, recherche indexée et sauvegardes.

use super::*;

impl App {
    pub(super) fn service_action(
        &mut self,
        id: window::Id,
        browser: &mut Browser,
        action: ServiceAction,
    ) -> Task<Message> {
        match action {
            ServiceAction::Plugins => {
                self.net.ready = Protocol::ALL
                    .into_iter()
                    .filter(|protocol| network::available(*protocol))
                    .collect();
                browser.status = None;
                browser.dialog = Some(Dialog::Plugins);
            }
            ServiceAction::IndexEnabled(enabled) => {
                self.settings.plugins.index = enabled;
                return Task::batch([self.save_settings(id), self.refresh(id, browser)]);
            }
            ServiceAction::BackupEnabled(enabled) => {
                self.settings.plugins.backup = enabled;
                return self.save_settings(id);
            }
            ServiceAction::ArchiveEnabled(enabled) => {
                self.settings.plugins.archive = enabled;
                return self.save_settings(id);
            }
            ServiceAction::TerminalEnabled(enabled) => {
                self.settings.plugins.terminal = enabled;
                return self.save_settings(id);
            }
            ServiceAction::TerminalChoice(kind) => {
                use crate::terminal::ChoiceKind;
                self.terminal_custom = kind == ChoiceKind::Custom;
                self.terminal_draft = None;
                match kind {
                    ChoiceKind::Desktop => self.settings.terminal.clear(),
                    ChoiceKind::Known(program) => self.settings.terminal = vec![program.into()],
                    // La commande en cours sert de point de départ.
                    ChoiceKind::Custom => self.settings.terminal = self.terminal_line(),
                }
                return self.save_settings(id);
            }
            ServiceAction::TerminalCommand(text) => {
                self.terminal_custom = true;
                self.settings.terminal = text.split_whitespace().map(String::from).collect();
                self.terminal_draft = Some(text);
                return self.save_settings(id);
            }
            ServiceAction::ChecksumEnabled(enabled) => {
                self.settings.plugins.checksum = enabled;
                if !enabled {
                    // La fenêtre en cours est hors de la table le temps de
                    // l'action : elle d'abord, puis les autres.
                    for browser in std::iter::once(browser).chain(self.browsers.values_mut()) {
                        for pane in &mut browser.panes {
                            for tab in &mut pane.tabs {
                                tab.clear_checksums();
                            }
                        }
                    }
                }
                return self.save_settings(id);
            }
            ServiceAction::OpenBackup => {
                return self.backup_selection(id, browser, crate::backup::Request::List, true);
            }
            ServiceAction::AddToBackup => {
                let sources = selected_paths(browser);
                if !sources.is_empty() {
                    return self.backup_selection(
                        id,
                        browser,
                        crate::backup::Request::Add(sources),
                        true,
                    );
                }
            }
            ServiceAction::TimeMachine => {
                let paths = selected_paths(browser);
                if self.settings.plugins.backup && self.backup.available && !paths.is_empty() {
                    let request = self.id();
                    browser.dialog = Some(Dialog::TimeMachine(backup::Timeline::new(
                        request,
                        paths.clone(),
                    )));
                    return Task::perform(backup::history(paths), move |result| {
                        Message::BackupHistory(id, request, result)
                    });
                }
            }
            ServiceAction::ChooseBackupDate(index) => {
                if let Some(Dialog::TimeMachine(timeline)) = &mut browser.dialog
                    && timeline.busy.is_none()
                    && let Some(version) = timeline.versions.get(index)
                {
                    let request = self.id();
                    timeline.request = request;
                    timeline.selected = Some(index);
                    timeline.found = None;
                    timeline.error = None;
                    timeline.results = None;
                    timeline.busy = Some(Work::Check);
                    return Task::perform(
                        backup::check(version.id.clone(), timeline.paths.clone()),
                        move |result| Message::BackupChecked(id, request, result),
                    );
                }
            }
            ServiceAction::RestoreBackupVersion => {
                if let Some(Dialog::TimeMachine(timeline)) = &mut browser.dialog
                    && timeline.can_restore()
                    && let Some(index) = timeline.selected
                    && let Some(paths) = &timeline.found
                {
                    let request = self.id();
                    timeline.request = request;
                    timeline.error = None;
                    timeline.busy = Some(Work::Restore);
                    return Task::perform(
                        backup::restore(timeline.versions[index].id.clone(), paths.clone()),
                        move |result| Message::BackupRestored(id, request, result),
                    );
                }
            }
            ServiceAction::RemoveFromBackup(path) => {
                return self.backup_selection(
                    id,
                    browser,
                    crate::backup::Request::Remove(path),
                    true,
                );
            }
            ServiceAction::SearchBackend(backend) => {
                self.settings.plugins.search = backend;
                browser.search_input =
                    search_input(browser.tab().place(), self.settings.plugins.engine());
                return self.save_settings(id);
            }
        }
        Task::none()
    }
}
