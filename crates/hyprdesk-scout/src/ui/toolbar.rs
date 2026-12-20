//! Barre d'outils, recherche et barre d'adresse.

use super::*;
use iced::widget::column;

impl<'a> Ui<'a> {
    pub(super) fn toolbar(self, browser: &'a Browser) -> El<'a> {
        let tab = browser.tab();
        let navigation = row![
            self.glyph(
                "left",
                (!tab.back.is_empty()).then_some(Action::Nav(NavAction::Back)),
                self.hinted("Back", Command::Back),
                false
            ),
            self.glyph(
                "right",
                (!tab.forward.is_empty()).then_some(Action::Nav(NavAction::Forward)),
                self.hinted("Forward", Command::Forward),
                false
            ),
            self.glyph(
                "up",
                Some(Action::Nav(NavAction::Parent)),
                self.hinted("Parent folder", Command::Parent),
                false
            ),
            // Le dossier personnel en un clic (MLG-580), en surbrillance
            // quand on y est.
            self.glyph(
                "home",
                Some(Action::Nav(NavAction::Navigate(Route::Local(
                    self.app.roots.home.clone()
                )))),
                self.hinted("Home folder", Command::Home),
                matches!(tab.place(), Place::Local(path) if *path == self.app.roots.home)
            ),
            // Relire le dossier affiché (F5, MLG-517).
            self.glyph(
                "reload",
                Some(Action::Nav(NavAction::Reload)),
                self.hinted("Refresh", Command::Reload),
                false
            ),
        ]
        .spacing(2);
        let mut modes = row![].spacing(2);
        for (mode, name, hint) in [
            (Mode::Icons, "grid", "Icons"),
            (Mode::List, "list", "List"),
            (Mode::Columns, "columns", "Columns"),
            (Mode::Gallery, "gallery", "Gallery"),
        ] {
            modes = modes.push(self.glyph(
                name,
                Some(Action::Tab(TabAction::Mode(mode))),
                hint,
                tab.mode == mode,
            ));
        }
        let modes = self.panel(modes, self.design.background, 9.).padding(2);
        // Tri et filtre par type, pour toutes les vues (la Liste a aussi ses
        // en-têtes) ; en surbrillance quand un filtre cache des éléments.
        let view = self.glyph(
            "sort",
            Some(Action::Tab(TabAction::ViewMenu)),
            "Sort and filter",
            tab.filter.is_some(),
        );
        let mut tools = row![navigation, modes, view]
            .spacing(10)
            .align_y(Alignment::Center);
        if browser.size.width >= 800. {
            tools = tools.push(self.glyph(
                "split",
                Some(Action::Tab(TabAction::Split)),
                "Split view",
                browser.panes.len() > 1,
            ));
        }
        tools = tools.push(Space::new().width(Fill));
        if browser.size.width >= 850. {
            tools = tools.push(self.search(browser).width(235));
        } else {
            tools = tools.push(self.glyph(
                "search",
                Some(Action::Nav(NavAction::FocusSearch)),
                "Search",
                browser.show_search,
            ));
        }
        if browser.size.width >= 705. {
            tools = tools
                .push(self.glyph(
                    "sidebar",
                    Some(Action::Shell(ShellAction::Sidebar)),
                    "Show sidebar",
                    self.app.settings.sidebar,
                ))
                .push(self.glyph(
                    "info",
                    Some(Action::Shell(ShellAction::Inspector)),
                    "Show inspector",
                    self.app.settings.inspector,
                ));
        }
        tools = tools
            .push(self.glyph(
                "plus",
                Some(Action::Tab(TabAction::NewTab)),
                "New tab",
                false,
            ))
            .push(self.glyph(
                "dots",
                Some(Action::Shell(ShellAction::Actions)),
                "Actions",
                false,
            ));
        self.panel(tools, self.design.surface, 11.)
            .padding([5, 8])
            .width(Fill)
            .into()
    }

    pub(super) fn search(self, browser: &'a Browser) -> widget::TextInput<'a, Message> {
        text_input(
            self.tr_label("Search filenames or enter a filter"),
            &browser.search_input,
        )
        .id(input_id(self.id, "search"))
        .on_input(move |value| self.act(Action::Nav(NavAction::SearchInput(value))))
        .on_submit(self.act(Action::Nav(NavAction::SubmitSearch)))
        .padding([6, 9])
        .size(self.size())
    }

    pub(super) fn inline_input(self, browser: &'a Browser) -> El<'a> {
        if let Some(value) = &browser.path_input {
            let field = row![
                self.caption(self.tr_label("Path")),
                text_input(self.tr_label("Edit path"), value)
                    .id(input_id(self.id, "path"))
                    .on_input(move |value| self.act(Action::Nav(NavAction::PathInput(value))))
                    .on_submit(self.act(Action::Nav(NavAction::SubmitPath)))
                    .padding(7)
                    .size(self.size()),
                self.control("Open", Action::Nav(NavAction::SubmitPath)),
                self.control("Cancel", Action::Panel(PanelAction::Dismiss)),
            ]
            .spacing(10)
            .align_y(Alignment::Center);
            // Même arbre avec ou sans propositions : le champ garde le focus
            // quand la liste apparaît.
            if browser.path_completions.is_empty() {
                return column![field].into();
            }
            // Dossiers qui complètent la saisie (MLG-518) : Tab ou clic
            // complète, les flèches choisissent, Entrée ouvre.
            let mut list = column![].spacing(1);
            for (index, completion) in browser.path_completions.iter().enumerate() {
                let name = completion
                    .trim_end_matches('/')
                    .rsplit('/')
                    .next()
                    .unwrap_or(completion);
                list = list.push(
                    self.button(
                        row![
                            glyph("folder", 15., self.design.accent),
                            text(name.to_string()).size(self.size()),
                        ]
                        .spacing(8)
                        .align_y(Alignment::Center),
                        Some(Action::Nav(NavAction::PathComplete(Some(index)))),
                        browser.path_pick == Some(index),
                    )
                    .width(Fill),
                );
            }
            column![
                field,
                self.panel(list, self.design.raised, 9.)
                    .padding(4)
                    .max_width(520),
            ]
            .spacing(6)
            .into()
        } else {
            row![
                self.search(browser),
                self.control("Search", Action::Nav(NavAction::SubmitSearch))
            ]
            .spacing(8)
            .align_y(Alignment::Center)
            .into()
        }
    }
}
