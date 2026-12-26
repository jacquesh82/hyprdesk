//! Onglets, volets, mode et tri de la vue.

use super::*;

impl App {
    pub(super) fn tabs_action(
        &mut self,
        id: window::Id,
        browser: &mut Browser,
        action: TabAction,
    ) -> Task<Message> {
        match action {
            TabAction::Zoom(pane, zoom) => return self.zoom_view(id, browser, pane, zoom),
            TabAction::NewTab => {
                return self.push_tab(
                    id,
                    browser,
                    Place::Local(self.roots.home.clone()),
                    self.settings.default_mode,
                );
            }
            TabAction::NewWindow => {
                let tab = self.new_tab(browser.tab().place().clone(), browser.tab().mode);
                return self.new_browser(vec![tab], 0);
            }
            TabAction::Tab(index) => return self.switch_tab(id, browser, index),
            TabAction::TabMenu(index) => {
                browser.dialog = Some(Dialog::Context {
                    at: browser.pointer,
                    menu: Menu::Tab(index),
                });
                return self.switch_tab(id, browser, index);
            }
            TabAction::CloseTab(index) => return self.remove_tab(id, browser, index),
            TabAction::ReopenTab => {
                if let Some((place, mode)) = browser.pane_mut().closed.pop() {
                    return self.push_tab(id, browser, place, mode);
                }
            }
            TabAction::DuplicateTab => {
                browser.dialog = None;
                return self.push_tab(
                    id,
                    browser,
                    browser.tab().place().clone(),
                    browser.tab().mode,
                );
            }
            TabAction::DetachTab => {
                browser.dialog = None;
                let index = browser.pane().active;
                if browser.pane().tabs.len() < 2 {
                    return Task::none();
                }
                let tab = browser.pane_mut().tabs.remove(index);
                let active = index.min(browser.pane().tabs.len() - 1);
                return Task::batch([
                    self.new_browser(vec![tab], 0),
                    self.switch_tab(id, browser, active),
                ]);
            }
            TabAction::Pane(index) => {
                if index < browser.panes.len() {
                    browser.active = index;
                    return self.switch_tab(id, browser, browser.pane().active);
                }
            }
            TabAction::Mode(mode) => {
                browser.dialog = None;
                let view = self.set_mode(id, browser, mode);
                let keep = self.keep_view(id, browser, |view| view.mode = Some(mode));
                return Task::batch([view, keep]);
            }
            TabAction::Split => {
                browser.dialog = None;
                if browser.panes.len() == 2 {
                    browser.panes.remove(1 - browser.active);
                    browser.active = 0;
                } else {
                    let tab = self.new_tab(
                        Place::Local(browser.primary_path(&self.roots.home)),
                        browser.tab().mode,
                    );
                    browser.panes.push(Pane::new(vec![tab], 0));
                    let second = browser.panes[1].tab_mut();
                    let load = self.load(id, second, 0);
                    return Task::batch([load, reveal_tabs(id, browser)]);
                }
            }
            TabAction::Sort(sort) => {
                let tab = browser.tab_mut();
                if tab.sort == sort {
                    tab.descending = !tab.descending;
                } else {
                    tab.sort = sort;
                    tab.descending = false;
                }
                let order = crate::folder_views::Order {
                    by: tab.sort,
                    descending: tab.descending,
                };
                browser.dialog = None;
                let keep = self.keep_view(id, browser, |view| view.order = Some(order));
                return Task::batch([self.refresh(id, browser), keep]);
            }
            TabAction::ForgetView => return self.forget_view(id, browser),
            TabAction::Filter(kind) => {
                let tab = browser.tab_mut();
                // Choisir le filtre déjà actif le retire.
                tab.filter = if tab.filter == kind { None } else { kind };
                browser.dialog = None;
                return self.refresh(id, browser);
            }
            // Sous le bouton, comme le menu ⋯ ; il se recale dans la fenêtre.
            TabAction::ViewMenu => {
                browser.dialog = Some(Dialog::Context {
                    at: iced::Point::new(browser.pointer.x, 50.),
                    menu: Menu::View,
                });
            }
            // L'appui est déjà relevé (Message::Pointer passe avant) : la
            // largeur suivra le pointeur depuis là.
            TabAction::ColumnGrab(column) => {
                browser.column_grab = Some(crate::columns::ColumnGrab {
                    column,
                    origin: browser.press.x,
                    start: self.settings.list_columns.width(column),
                });
            }
            TabAction::ColumnWidthReset(column) => {
                browser.column_grab = None;
                self.settings
                    .list_columns
                    .set_width(column, column.default_width());
                return self.save_settings(id);
            }
            TabAction::ToggleColumn(column) => {
                self.settings.list_columns.toggle(column);
                return self.save_settings(id);
            }
            TabAction::ResetColumns => {
                self.settings.list_columns = Default::default();
                return self.save_settings(id);
            }
            TabAction::ColumnsMenu => {
                browser.dialog = Some(Dialog::Context {
                    at: browser.pointer,
                    menu: Menu::Columns,
                });
            }
        }
        Task::none()
    }

    /// Passe l'onglet actif à `mode`, sans rien retenir pour son dossier.
    pub(super) fn set_mode(
        &mut self,
        id: window::Id,
        browser: &mut Browser,
        mode: Mode,
    ) -> Task<Message> {
        let tab = browser.tab_mut();
        if tab.mode == mode {
            return Task::none();
        }
        if tab.slots.len() > 1
            && let Some(last) = tab.slots.pop()
        {
            tab.slots.clear();
            tab.slots.push(last);
            tab.active = 0;
        }
        tab.mode = mode;
        tab.slot_mut().scroll.offset = 0.;
        if mode == Mode::Gallery && tab.slot().selected.is_empty() {
            tab.slot_mut().select(0, false, false);
        }
        tab.clear_previews();
        self.activate(id, browser)
    }
}
