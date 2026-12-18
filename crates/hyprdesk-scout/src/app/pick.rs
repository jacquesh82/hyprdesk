//! Sélection : clics, curseur, lasso, ouverture des éléments choisis.

use super::*;

impl App {
    pub(super) fn pick_action(
        &mut self,
        id: window::Id,
        browser: &mut Browser,
        action: PickAction,
    ) -> Task<Message> {
        match action {
            PickAction::SelectAll => {
                let slot = browser.tab_mut().slot_mut();
                slot.selected = slot.entries.iter().map(|item| item.path.clone()).collect();
                slot.cursor = (!slot.entries.is_empty()).then_some(0);
                return self.update_preview(id, browser, false);
            }
            PickAction::ClearSelection => {
                let slot = browser.tab_mut().slot_mut();
                slot.selected.clear();
                slot.cursor = None;
                slot.anchor = None;
                return self.update_preview(id, browser, false);
            }
            PickAction::Entry {
                tab,
                slot,
                index,
                path,
                open,
                menu,
            } => {
                if browser
                    .find(tab)
                    .and_then(|tab| tab.slots.get(slot))
                    .and_then(|slot| slot.entries.get(index))
                    .is_some_and(|entry| entry.path == path)
                {
                    return self.select_entry(id, browser, tab, slot, index, (open, menu));
                }
            }
            PickAction::MoveCursor(delta, extend) => {
                return self.move_cursor(id, browser, delta, extend);
            }
            PickAction::OpenSelected
            | PickAction::OpenSelectedTab
            | PickAction::OpenSelectedWindow => {
                browser.dialog = None;
                // Fenêtre de choix, rien de choisi : Entrée valide le
                // dialogue (le nom à enregistrer, le dossier affiché).
                if browser.chooser.is_some() && browser.tab().slot().current().is_none() {
                    return self.chooser_action(id, browser, ChooserAction::Submit);
                }
                if let Some(entry) = browser.tab().slot().current().cloned() {
                    let target = match action {
                        PickAction::OpenSelectedTab => OpenTarget::Tab,
                        PickAction::OpenSelectedWindow => OpenTarget::Window,
                        _ => OpenTarget::Current,
                    };
                    return self.open_entry(id, browser, entry, target);
                }
            }
            PickAction::BackgroundClick(tab) => {
                if let Some(pane) = browser.panes.iter().position(|pane| pane.tab().id == tab) {
                    browser.active = pane;
                }
                return self.action(id, browser, Action::Pick(PickAction::ClearSelection));
            }
            PickAction::Lasso {
                tab,
                slot,
                area,
                done,
            } => {
                let Some(pane) = browser.panes.iter().position(|pane| pane.tab().id == tab) else {
                    return Task::none();
                };
                browser.active = pane;
                let add = browser.modifiers.control() || browser.modifiers.shift();
                let text_size = self.design.typography.body_size;
                let (icon_size, row_size) = (self.settings.icon_size, self.settings.row_size);
                let tab = browser.tab_mut();
                let layout = if tab.mode == Mode::Icons {
                    Layout::Grid {
                        icon_size,
                        text_size,
                    }
                } else {
                    Layout::List {
                        icon_size: row_size,
                        text_size,
                    }
                };
                let Some(view) = tab.slots.get_mut(slot) else {
                    return Task::none();
                };
                let base = view
                    .lasso_base
                    .get_or_insert_with(|| {
                        if add {
                            view.selected.clone()
                        } else {
                            HashSet::new()
                        }
                    })
                    .clone();
                let hits = lasso_hits(layout, view.entries.len(), view.scroll.width, area);
                view.selected = hyprdesk_files::selection::lasso(
                    Some(&base),
                    hits.iter().map(|index| view.entries[*index].path.clone()),
                );
                view.cursor = hits.last().copied();
                view.anchor = hits.first().copied();
                tab.active = slot;
                if !done {
                    return Task::none();
                }
                tab.slots[slot].lasso_base = None;
                return self.update_preview(id, browser, false);
            }
            PickAction::BackgroundMenu(pane) => {
                if pane < browser.panes.len() {
                    browser.active = pane;
                }
                let task = self.action(id, browser, Action::Pick(PickAction::ClearSelection));
                browser.dialog = Some(Dialog::Context {
                    at: browser.pointer,
                    menu: Menu::Folder,
                });
                return task;
            }
        }
        Task::none()
    }
}
