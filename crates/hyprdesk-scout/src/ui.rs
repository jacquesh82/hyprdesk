use crate::keymap::Command;
use crate::{
    app::{
        App, Message, column_scroll_id, film_id, input_id, location_label, palette_actions,
        scroll_id, thumb_edge,
    },
    browser::{
        Action, Admin, Browser, Dialog, FILM_PITCH, GRID_PADDING, LIST_PADDING, Look, Menu, Route,
        Slot, Tab, TextCommand, grid_columns, grid_pitch, list_pitch, visible,
    },
    config::Appearance,
    filename::Filename,
    layout::{Block, Edge, Piece, Spot},
    locale::Lang,
    model::{
        Entry, Kind, Mode, Place, Sort, byte_size, date, decode_path, display_name, valid_name,
    },
    operations::{Collision, Operation},
    plugins::{Protocol, SearchBackend},
    preview::{self, Preview},
    theme::{Design, fill, mix},
};
use iced::{
    Alignment, Border, Color, ContentFit, Element, Fill, Radians, Rotation, alignment,
    widget::{
        self, Space, button, column, container, mouse_area, opaque, row, scrollable, sensor,
        slider, stack, svg, text, text_input, toggler, tooltip,
    },
    window,
};
use std::{
    borrow::Cow,
    path::{Path, PathBuf},
};

pub fn view(app: &App, id: window::Id) -> Element<'_, Message> {
    let ui = Ui {
        app,
        id,
        design: app.design,
        lang: app.lang,
    };
    if let Some(browser) = app.browsers.get(&id) {
        crate::pointer::pointer(ui.browser(browser), move |event| {
            Message::Pointer(id, event)
        })
        .tracking(
            browser.drag.is_some()
                || browser
                    .arrange
                    .as_ref()
                    .is_some_and(|arrange| arrange.grab.is_some()),
        )
        .into()
    } else if let Some(look) = app.looks.get(&id) {
        ui.quicklook(look)
    } else {
        Space::new().into()
    }
}

type El<'a> = Element<'a, Message>;

/// Entrée de menu : libellé, raccourci, action, et si elle détruit.
/// Entrée de menu : libellé (traduit au rendu s'il est fixe, tel quel s'il
/// est composé, comme « Ouvrir avec Firefox »), raccourci, action, danger.
type MenuItem = (Cow<'static, str>, Option<&'static str>, Action, bool);

#[derive(Clone, Copy)]
struct Ui<'a> {
    app: &'a App,
    id: window::Id,
    design: Design,
    lang: Lang,
}

impl<'a> Ui<'a> {
    fn act(self, action: Action) -> Message {
        Message::Act(self.id, action)
    }

    fn tr_label(self, label: &'static str) -> &'static str {
        self.lang.get(label)
    }

    /// Le raccourci d'une commande dans le jeu choisi (MLG-559).
    fn keys(self, command: Command) -> Option<&'static str> {
        self.app.settings.keymap.label(command, self.lang)
    }

    /// Bulle d'un bouton : son nom, et son raccourci s'il en a un.
    fn hinted(self, label: &'static str, command: Command) -> &'static str {
        match self.keys(command) {
            Some(keys) => crate::keymap::intern(format!("{} · {keys}", self.tr_label(label))),
            None => label,
        }
    }

    fn size(self) -> f32 {
        self.design.typography.body_size
    }

    fn caption(self, value: impl widget::text::IntoFragment<'a>) -> widget::Text<'a> {
        text(value)
            .size(self.design.typography.caption_size)
            .font(self.design.typography.body)
            .color(self.design.muted)
    }

    fn body(self, value: impl widget::text::IntoFragment<'a>) -> widget::Text<'a> {
        text(value)
            .size(self.size())
            .font(self.design.typography.body)
            .color(self.design.ink)
    }

    fn heading(self, value: impl widget::text::IntoFragment<'a>) -> widget::Text<'a> {
        self.body(value)
            .size(self.design.typography.title_size)
            .font(self.design.typography.title)
    }

    fn panel(
        self,
        content: impl Into<El<'a>>,
        background: Color,
        radius: f32,
    ) -> widget::Container<'a, Message> {
        let design = self.design;
        container(content).style(move |_| container::Style {
            background: fill(background),
            border: design.border(radius),
            text_color: Some(design.ink),
            ..Default::default()
        })
    }

    fn rule(self) -> El<'a> {
        let line = self.design.line;
        container(Space::new())
            .height(1)
            .width(Fill)
            .style(move |_| container::Style {
                background: fill(line),
                ..Default::default()
            })
            .into()
    }

    fn button(
        self,
        content: impl Into<El<'a>>,
        action: Option<Action>,
        selected: bool,
    ) -> widget::Button<'a, Message> {
        let d = self.design;
        button(content)
            .on_press_maybe(action.map(|action| self.act(action)))
            .padding([5, 8])
            .style(move |_, status| {
                let (background, border, text) = match status {
                    button::Status::Disabled => (None, Color::TRANSPARENT, d.muted),
                    button::Status::Pressed => (fill(d.selection), d.accent, d.ink),
                    button::Status::Hovered => (fill(mix(d.raised, d.accent, 0.13)), d.line, d.ink),
                    _ if selected => (fill(d.selection), mix(d.line, d.accent, 0.52), d.ink),
                    _ => (None, Color::TRANSPARENT, d.ink),
                };
                button::Style {
                    background,
                    text_color: text,
                    border: Border {
                        color: border,
                        width: 1.,
                        radius: 7.0.into(),
                    },
                    ..Default::default()
                }
            })
    }

    fn control(self, label: &'static str, action: Action) -> widget::Button<'a, Message> {
        self.button(
            text(self.tr_label(label)).size(self.size()),
            Some(action),
            false,
        )
    }

    fn glyph(
        self,
        name: &'static str,
        action: Option<Action>,
        hint: &'static str,
        selected: bool,
    ) -> El<'a> {
        let color = if action.is_none() {
            self.design.muted
        } else if selected {
            self.design.accent
        } else {
            self.design.ink
        };
        let button = self
            .button(glyph(name, 17., color), action, selected)
            .width(34)
            .height(33);
        tooltip(
            button,
            self.panel(
                self.body(self.tr_label(hint)).size(12),
                self.design.raised,
                7.,
            )
            .padding([5, 8]),
            tooltip::Position::Bottom,
        )
        .gap(6)
        .into()
    }

    fn browser(self, browser: &'a Browser) -> El<'a> {
        let arranging = browser.arrange.is_some();
        let mut files = row![].height(Fill).width(Fill).spacing(8);
        for (index, pane) in browser.panes.iter().enumerate() {
            let tab = pane.tab();
            // Clic droit sur le fond : menu du dossier. Un élément cliqué
            // capture l'appui et ouvre le sien.
            let mut body = mouse_area(self.content(tab))
                .on_right_press(self.act(Action::BackgroundMenu(index)));
            // Déposé sur le fond (ou sur un fichier) : dans le dossier affiché.
            if self.dragging().is_some() {
                body = body.on_release(self.act(Action::DropOnPane(index)));
            }
            let content = column![self.pane_header(browser, index, tab), self.rule(), body,]
                .height(Fill)
                .width(Fill);
            files = files.push(
                self.panel(content, self.design.surface, 11.)
                    .clip(true)
                    .width(Fill)
                    .height(Fill),
            );
        }
        // Les fichiers restent au centre ; les blocs se rangent sur les
        // quatre bords selon la disposition (MLG-563).
        let files: El<'a> = if arranging {
            self.arrange_center(files.into())
        } else {
            files.into()
        };
        let mut middle = widget::Row::with_children(self.edge(browser, Edge::Left))
            .height(Fill)
            .spacing(8);
        middle = middle.push(files);
        middle = middle.extend(self.edge(browser, Edge::Right));
        let mut body = column![].width(Fill).height(Fill).spacing(8);
        if arranging {
            body = body.push(self.arrange_banner());
        }
        body = body.extend(self.edge(browser, Edge::Top));
        if browser.path_input.is_some() || (browser.show_search && browser.size.width < 850.) {
            body = body.push(self.inline_input(browser));
        }
        body = body.push(middle).extend(self.edge(browser, Edge::Bottom));
        let base: El<'a> = container(body)
            .padding([9, 10])
            .width(Fill)
            .height(Fill)
            .into();
        let base = match self.dragging() {
            Some(drag) => stack![base, self.drag_chip(drag)].into(),
            None => base,
        };
        let base = match self.grabbed(browser) {
            Some(grab) => stack![base, self.arrange_chip(browser, grab)].into(),
            None => base,
        };
        if let Some(Dialog::Context { at, menu }) = &browser.dialog {
            return self.context_menu(base, browser, *at, *menu);
        }
        if let Some(dialog) = &browser.dialog {
            let darken = Color {
                a: if self.design.dark { 0.59 } else { 0.33 },
                ..self.design.background
            };
            let card = self.dialog(browser, dialog);
            let shell = container(card)
                .center_x(Fill)
                .center_y(Fill)
                .padding(18)
                .style(move |_| container::Style {
                    background: fill(darken),
                    ..Default::default()
                });
            stack![base, opaque(shell)].into()
        } else {
            base
        }
    }

    fn toolbar(self, browser: &'a Browser) -> El<'a> {
        let tab = browser.tab();
        let navigation = row![
            self.glyph(
                "left",
                (!tab.back.is_empty()).then_some(Action::Back),
                self.hinted("Back", Command::Back),
                false
            ),
            self.glyph(
                "right",
                (!tab.forward.is_empty()).then_some(Action::Forward),
                self.hinted("Forward", Command::Forward),
                false
            ),
            self.glyph(
                "up",
                Some(Action::Parent),
                self.hinted("Parent folder", Command::Parent),
                false
            ),
            // Relire le dossier affiché (F5, MLG-517).
            self.glyph(
                "reload",
                Some(Action::Reload),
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
            modes = modes.push(self.glyph(name, Some(Action::Mode(mode)), hint, tab.mode == mode));
        }
        let modes = self.panel(modes, self.design.background, 9.).padding(2);
        let mut tools = row![navigation, modes]
            .spacing(10)
            .align_y(Alignment::Center);
        if browser.size.width >= 800. {
            tools = tools.push(self.glyph(
                "split",
                Some(Action::Split),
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
                Some(Action::FocusSearch),
                "Search",
                browser.show_search,
            ));
        }
        if browser.size.width >= 705. {
            tools = tools
                .push(self.glyph(
                    "sidebar",
                    Some(Action::Sidebar),
                    "Show sidebar",
                    self.app.settings.sidebar,
                ))
                .push(self.glyph(
                    "info",
                    Some(Action::Inspector),
                    "Show inspector",
                    self.app.settings.inspector,
                ));
        }
        tools = tools
            .push(self.glyph("plus", Some(Action::NewTab), "New tab", false))
            .push(self.glyph("dots", Some(Action::Actions), "Actions", false));
        self.panel(tools, self.design.surface, 11.)
            .padding([5, 8])
            .width(Fill)
            .into()
    }

    fn search(self, browser: &'a Browser) -> widget::TextInput<'a, Message> {
        text_input(
            self.tr_label("Search filenames or enter a filter"),
            &browser.search_input,
        )
        .id(input_id(self.id, "search"))
        .on_input(move |value| self.act(Action::SearchInput(value)))
        .on_submit(self.act(Action::SubmitSearch))
        .padding([6, 9])
        .size(self.size())
    }

    fn inline_input(self, browser: &'a Browser) -> El<'a> {
        if let Some(value) = &browser.path_input {
            let field = row![
                self.caption(self.tr_label("Path")),
                text_input(self.tr_label("Edit path"), value)
                    .id(input_id(self.id, "path"))
                    .on_input(move |value| self.act(Action::PathInput(value)))
                    .on_submit(self.act(Action::SubmitPath))
                    .padding(7)
                    .size(self.size()),
                self.control("Open", Action::SubmitPath),
                self.control("Cancel", Action::Dismiss),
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
                        Some(Action::PathComplete(Some(index))),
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
                self.control("Search", Action::SubmitSearch)
            ]
            .spacing(8)
            .align_y(Alignment::Center)
            .into()
        }
    }

    fn sidebar(self, browser: &'a Browser) -> El<'a> {
        if browser.arrange.is_some() {
            return self.sidebar_arranged(browser);
        }
        let tab = browser.tab();
        let mut groups = column![].spacing(5);
        // Sections dans l'ordre choisi en mode Disposition (MLG-563).
        for &section in &self.app.settings.layout.sections {
            match section {
                0 => {
                    groups = groups.push(self.group("Favorites", 0, browser.sidebar_sections[0]));
                    if browser.sidebar_sections[0] {
                        groups = groups.push(self.location(
                            self.tr_label("Home").into(),
                            "home",
                            Route::Local(self.app.roots.home.clone()),
                            tab,
                            None,
                        ));
                        for (key, path) in &self.app.user_dirs {
                            let icon = match key.as_str() {
                                "DOWNLOAD" => "down",
                                "PICTURES" => "gallery",
                                "MUSIC" => "music",
                                "VIDEOS" => "play",
                                "DOCUMENTS" => "file",
                                _ => "folder",
                            };
                            groups = groups.push(self.location(
                                self.lang.user_dir(key).into(),
                                icon,
                                Route::Local(path.clone()),
                                tab,
                                None,
                            ));
                        }
                        for path in &self.app.settings.favorites {
                            let path = decode_path(path.clone());
                            groups = groups.push(self.location(
                                display_name(&path),
                                "star",
                                Route::Local(path.clone()),
                                tab,
                                Some(Action::RemoveFavorite(path)),
                            ));
                        }
                        groups = groups.push(self.control("Add to favorites", Action::AddFavorite));
                    }
                }
                4 => {
                    let plugins = &self.app.settings.plugins;
                    if !plugins.connections.is_empty()
                        || !plugins.network.is_empty()
                        || !self.app.mounts.is_empty()
                    {
                        groups = groups.push(self.group("Network", 4, browser.sidebar_sections[4]));
                        if browser.sidebar_sections[4] {
                            for profile in &plugins.connections {
                                let path = self
                                    .app
                                    .mounts
                                    .iter()
                                    .find(|mount| mount.server.uri == profile.uri)
                                    .and_then(|mount| mount.path.as_deref());
                                groups =
                                    groups.push(self.network_location(
                                        profile.display_label(),
                                        &profile.uri,
                                        (!self.app.network_busy()).then(|| {
                                            Action::OpenSavedConnection(profile.uri.clone())
                                        }),
                                        path,
                                        tab,
                                    ));
                            }
                            for mount in &self.app.mounts {
                                if let Some(path) = &mount.path
                                    && !plugins
                                        .connections
                                        .iter()
                                        .any(|profile| profile.uri == mount.server.uri)
                                {
                                    groups = groups.push(self.network_location(
                                        mount.server.display_label(),
                                        &mount.server.uri,
                                        Some(Action::Navigate(Route::Local(path.clone()))),
                                        Some(path),
                                        tab,
                                    ));
                                }
                            }
                            groups =
                                groups.push(self.control("Manage connections", Action::Plugins));
                        }
                    }
                }
                5 => {
                    if self.app.disks.iter().any(|volume| volume.removable) {
                        groups = groups.push(self.group(
                            "Removable devices",
                            5,
                            browser.sidebar_sections[5],
                        ));
                        if browser.sidebar_sections[5] {
                            for volume in self.app.disks.iter().filter(|volume| volume.removable) {
                                groups = groups.push(self.volume(volume, tab));
                            }
                        }
                    }
                }
                1 => {
                    groups = groups.push(self.group("Locations", 1, browser.sidebar_sections[1]));
                    if browser.sidebar_sections[1] {
                        groups = groups
                            .push(self.location(
                                self.tr_label("File system").into(),
                                "disk",
                                Route::Local(PathBuf::from("/")),
                                tab,
                                None,
                            ))
                            .push(self.location(
                                self.tr_label("Trash").into(),
                                "trash",
                                Route::Trash,
                                tab,
                                None,
                            ));
                        for volume in self.app.disks.iter().filter(|volume| !volume.removable) {
                            groups = groups.push(self.volume(volume, tab));
                        }
                        for path in &self.app.volumes {
                            if self
                                .app
                                .disks
                                .iter()
                                .any(|volume| volume.mount_points.contains(path))
                            {
                                continue;
                            }
                            groups = groups.push(self.location(
                                display_name(path),
                                "disk",
                                Route::Local(path.clone()),
                                tab,
                                None,
                            ));
                        }
                    }
                }
                2 => {
                    if !self.app.settings.smart.is_empty() {
                        groups = groups.push(self.group(
                            "Smart folders",
                            2,
                            browser.sidebar_sections[2],
                        ));
                        if browser.sidebar_sections[2] {
                            for (index, saved) in self.app.settings.smart.iter().enumerate() {
                                let route = Route::Search(
                                    decode_path(saved.root.clone()),
                                    saved.query.clone(),
                                    saved.backend,
                                );
                                groups = groups.push(self.location(
                                    saved.name.clone(),
                                    "search",
                                    route,
                                    tab,
                                    Some(Action::RemoveSearch(index)),
                                ));
                            }
                        }
                    }
                }
                3 if !self.app.settings.tags.is_empty() => {
                    groups = groups.push(self.group("Tags", 3, browser.sidebar_sections[3]));
                    if browser.sidebar_sections[3] {
                        for tag in &self.app.settings.tags {
                            let color = tag_color(&tag.color, self.design.accent);
                            let query = format!("tag:\"{}\"", tag.name);
                            let route = Route::Search(
                                self.app.roots.home.clone(),
                                query.clone(),
                                SearchBackend::Direct,
                            );
                            let active = matches!(tab.place(), Place::Search { query: current, .. } if *current == query);
                            let item = self
                                .button(
                                    row![
                                        self.body("●").color(color),
                                        one_line(tag.name.as_str(), self.size()).width(Fill)
                                    ]
                                    .spacing(9)
                                    .align_y(Alignment::Center),
                                    Some(Action::Navigate(route)),
                                    active,
                                )
                                .width(Fill);
                            groups = groups.push(
                                mouse_area(item)
                                    .on_right_press(self.act(Action::RenameTag(tag.id.clone()))),
                            );
                        }
                    }
                }
                _ => {}
            }
        }
        let rail = column![
            scrollable(groups)
                .direction(scrollable::Direction::Vertical(
                    scrollable::Scrollbar::new()
                        .width(4)
                        .scroller_width(4)
                        .spacing(4)
                ))
                .height(Fill)
                .width(Fill),
            self.rule(),
            row![
                self.glyph(
                    "activity",
                    Some(Action::Jobs),
                    "Operations",
                    self.app.jobs.iter().any(|job| job.outcome.is_none())
                ),
                self.control("Operations", Action::Jobs),
                Space::new().width(Fill),
                self.glyph("settings", Some(Action::Settings), "Settings", false),
            ]
            .align_y(Alignment::Center),
        ]
        .height(Fill)
        .spacing(6);
        self.panel(rail, self.design.background, 11.)
            .padding(8)
            .width(self.app.settings.sidebar_width)
            .height(Fill)
            .into()
    }

    /// Les blocs d'un bord, dans l'ordre de la disposition. En mode
    /// Disposition, pendant un glissé, un emplacement de dépôt s'intercale
    /// entre eux s'il peut recevoir ce qui est glissé (MLG-563).
    fn edge(self, browser: &'a Browser, edge: Edge) -> Vec<El<'a>> {
        let blocks = self.app.settings.layout.edge(edge);
        let grab = self
            .grabbed(browser)
            .filter(|grab| grab.piece.accepts(Spot::Edge(edge, 0)));
        let mut items = Vec::new();
        for (index, block) in blocks.iter().enumerate() {
            if let Some(grab) = grab {
                items.push(self.spot(grab, Spot::Edge(edge, index), edge.horizontal()));
            }
            if let Some(element) = self.block(browser, *block) {
                items.push(element);
            }
        }
        if let Some(grab) = grab {
            items.push(self.spot(grab, Spot::Edge(edge, blocks.len()), edge.horizontal()));
        }
        items
    }

    /// Un bloc de la fenêtre ; rien s'il est masqué (hors mode Disposition,
    /// qui les montre tous pour qu'on puisse les placer).
    fn block(self, browser: &'a Browser, block: Block) -> Option<El<'a>> {
        let settings = &self.app.settings;
        let arranging = browser.arrange.is_some();
        let (element, shown) = match block {
            Block::Toolbar => (self.toolbar(browser), true),
            Block::Footer => (self.footer(browser), true),
            // La barre latérale se recompose elle-même en mode Disposition :
            // ses sections se glissent aussi.
            Block::Sidebar => {
                let shown = settings.sidebar && browser.size.width >= 700.;
                if !shown && !arranging {
                    return None;
                }
                return Some(self.sidebar(browser));
            }
            Block::Inspector => {
                let shown = settings.inspector && browser.size.width >= 950.;
                if !shown && !arranging {
                    return None;
                }
                let element = self
                    .panel(
                        self.inspector(browser.tab(), false),
                        self.design.surface,
                        11.,
                    )
                    .width(settings.inspector_width)
                    .height(Fill)
                    .padding(13)
                    .into();
                (element, shown)
            }
        };
        if !arranging {
            return Some(element);
        }
        Some(self.veil(browser, element, block, shown))
    }

    /// Voile d'un bloc en mode Disposition : son nom, et une prise pour le
    /// glisser. Il couvre le bloc, dont les commandes ne répondent plus.
    fn veil(self, browser: &'a Browser, element: El<'a>, block: Block, shown: bool) -> El<'a> {
        let d = self.design;
        let held = self
            .grabbed(browser)
            .is_some_and(|grab| grab.piece == Piece::Block(block));
        let label = self.arrange_label(block.glyph(), block.label(), !shown);
        let veil = container(label)
            .center_x(Fill)
            .center_y(Fill)
            .style(move |_| container::Style {
                background: fill(Color {
                    a: if held { 0.32 } else { 0.14 },
                    ..d.accent
                }),
                border: Border {
                    color: d.accent,
                    width: if held { 2. } else { 1. },
                    radius: 11.0.into(),
                },
                ..Default::default()
            });
        let veil = mouse_area(veil)
            .on_press(self.act(Action::ArrangeGrab(Piece::Block(block))))
            .interaction(iced::mouse::Interaction::Grab);
        stack![element, opaque(veil)].into()
    }

    /// Nom d'un bloc ou d'une section en mode Disposition.
    fn arrange_label(self, icon: &'static str, title: &'static str, hidden: bool) -> El<'a> {
        let mut label = row![
            glyph("grip", 14., self.design.muted),
            glyph(icon, 15., self.design.accent),
            self.body(self.tr_label(title))
                .font(self.design.typography.title)
                .wrapping(text::Wrapping::None),
        ]
        .spacing(7)
        .align_y(Alignment::Center);
        if hidden {
            label = label.push(self.caption(self.tr_label("hidden")));
        }
        self.panel(label, self.design.raised, 8.)
            .padding([5, 10])
            .into()
    }

    /// Les fichiers, au centre, ne se déplacent pas.
    fn arrange_center(self, files: El<'a>) -> El<'a> {
        let d = self.design;
        let label = self
            .panel(
                row![
                    glyph("folder", 15., d.muted),
                    self.body(self.tr_label("Files")).color(d.muted),
                ]
                .spacing(7)
                .align_y(Alignment::Center),
                d.raised,
                8.,
            )
            .padding([5, 10]);
        let veil = container(label)
            .center_x(Fill)
            .center_y(Fill)
            .style(move |_| container::Style {
                background: fill(Color {
                    a: if d.dark { 0.45 } else { 0.30 },
                    ..d.background
                }),
                border: d.border(11.),
                ..Default::default()
            });
        stack![files, opaque(veil)].into()
    }

    /// Emplacement de dépôt : une bande en travers d'un bord (barres), ou
    /// une colonne étroite (colonnes, sections).
    fn spot(self, grab: &'a crate::layout::Grab, spot: Spot, horizontal: bool) -> El<'a> {
        let d = self.design;
        let hot = grab.target == Some(spot);
        let mut strip = container(glyph("plus", 13., d.accent))
            .center_x(Fill)
            .center_y(Fill)
            .style(move |_| container::Style {
                background: fill(Color {
                    a: if hot { 0.40 } else { 0.10 },
                    ..d.accent
                }),
                border: Border {
                    color: Color {
                        a: if hot { 1. } else { 0.55 },
                        ..d.accent
                    },
                    width: if hot { 2. } else { 1. },
                    radius: 8.0.into(),
                },
                ..Default::default()
            });
        strip = if horizontal {
            strip.width(Fill).height(if hot { 40 } else { 26 })
        } else {
            strip.width(if hot { 64 } else { 36 }).height(Fill)
        };
        mouse_area(strip)
            .on_enter(self.act(Action::ArrangeHover(spot)))
            .on_exit(self.act(Action::ArrangeLeave(spot)))
            .on_release(self.act(Action::ArrangeDrop(spot)))
            .into()
    }

    /// Bandeau du mode Disposition : ce qu'on y fait, et comment en sortir.
    fn arrange_banner(self) -> El<'a> {
        let reset = self.app.settings.layout != crate::layout::Layout::default();
        let content = row![
            glyph("grip", 17., self.design.accent),
            column![
                self.body(self.tr_label("Layout")).font(self.design.typography.title),
                self.caption(self.tr_label(
                    "Drag a block to another edge or between two others; sidebar sections reorder too. Esc to finish."
                ))
                .wrapping(text::Wrapping::WordOrGlyph),
            ]
            .spacing(2)
            .width(Fill),
            self.button(
                self.body(self.tr_label("Reset layout")).color(if reset {
                    self.design.ink
                } else {
                    self.design.muted
                }),
                reset.then_some(Action::ArrangeReset),
                false
            ),
            self.button(
                self.body(self.tr_label("Done")),
                Some(Action::Arrange(false)),
                true
            ),
        ]
        .spacing(10)
        .align_y(Alignment::Center);
        let d = self.design;
        container(content)
            .padding([7, 12])
            .width(Fill)
            .style(move |_| container::Style {
                background: fill(mix(d.surface, d.accent, 0.12)),
                border: Border {
                    color: d.accent,
                    width: 1.,
                    radius: 11.0.into(),
                },
                text_color: Some(d.ink),
                ..Default::default()
            })
            .into()
    }

    /// La barre latérale en mode Disposition : une prise pour la déplacer
    /// tout entière, et ses sections, toutes, à réordonner.
    fn sidebar_arranged(self, browser: &'a Browser) -> El<'a> {
        let d = self.design;
        let settings = &self.app.settings;
        let shown = settings.sidebar && browser.size.width >= 700.;
        let held = self
            .grabbed(browser)
            .is_some_and(|grab| grab.piece == Piece::Block(Block::Sidebar));
        let handle = mouse_area(
            container(self.arrange_label(Block::Sidebar.glyph(), Block::Sidebar.label(), !shown))
                .center_x(Fill)
                .padding([4, 0]),
        )
        .on_press(self.act(Action::ArrangeGrab(Piece::Block(Block::Sidebar))))
        .interaction(iced::mouse::Interaction::Grab);
        let grab = self
            .grabbed(browser)
            .filter(|grab| matches!(grab.piece, Piece::Section(_)));
        let mut sections = column![].spacing(5);
        for (index, &section) in settings.layout.sections.iter().enumerate() {
            if let Some(grab) = grab {
                sections = sections.push(self.spot(grab, Spot::Section(index), true));
            }
            let lifted = grab.is_some_and(|grab| grab.piece == Piece::Section(section));
            let card = container(
                row![
                    glyph("grip", 13., d.muted),
                    self.caption(self.tr_label(crate::layout::section_label(section)))
                        .font(d.typography.title)
                        .color(if lifted { d.muted } else { d.ink }),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
            )
            .padding([8, 10])
            .width(Fill)
            .style(move |_| container::Style {
                background: fill(if lifted {
                    mix(d.surface, d.accent, 0.20)
                } else {
                    d.surface
                }),
                border: d.border(8.),
                text_color: Some(d.ink),
                ..Default::default()
            });
            sections = sections.push(
                mouse_area(card)
                    .on_press(self.act(Action::ArrangeGrab(Piece::Section(section))))
                    .interaction(iced::mouse::Interaction::Grab),
            );
        }
        if let Some(grab) = grab {
            sections =
                sections.push(self.spot(grab, Spot::Section(settings.layout.sections.len()), true));
        }
        let rail = column![
            handle,
            self.rule(),
            self.caption(self.tr_label("Sections")),
            scrollable(sections).height(Fill).width(Fill),
        ]
        .spacing(8)
        .height(Fill);
        container(rail)
            .padding(8)
            .width(settings.sidebar_width)
            .height(Fill)
            .style(move |_| container::Style {
                background: fill(mix(d.background, d.accent, if held { 0.22 } else { 0.07 })),
                border: Border {
                    color: d.accent,
                    width: if held { 2. } else { 1. },
                    radius: 11.0.into(),
                },
                text_color: Some(d.ink),
                ..Default::default()
            })
            .into()
    }

    /// Ce qui est glissé en mode Disposition, une fois le seuil franchi.
    fn grabbed(self, browser: &'a Browser) -> Option<&'a crate::layout::Grab> {
        browser
            .arrange
            .as_ref()
            .and_then(|arrange| arrange.grab.as_ref())
            .filter(|grab| grab.active)
    }

    /// Étiquette qui suit le pointeur pendant le glissé d'un bloc.
    fn arrange_chip(self, browser: &'a Browser, grab: &'a crate::layout::Grab) -> El<'a> {
        let (icon, title) = match grab.piece {
            Piece::Block(block) => (block.glyph(), block.label()),
            Piece::Section(section) => ("grip", crate::layout::section_label(section)),
        };
        container(self.arrange_label(icon, title, false))
            .padding(iced::Padding {
                // Près du bord droit, l'étiquette passe à gauche du pointeur.
                left: if grab.at.x + 260. > browser.size.width {
                    (grab.at.x - 240.).max(0.)
                } else {
                    grab.at.x + 16.
                },
                top: grab.at.y + 14.,
                ..iced::Padding::ZERO
            })
            .width(Fill)
            .height(Fill)
            .into()
    }

    fn group(self, title: &'static str, index: usize, open: bool) -> El<'a> {
        self.button(
            row![
                self.caption(self.tr_label(title))
                    .font(self.design.typography.title),
                Space::new().width(Fill),
                glyph(
                    if open { "down" } else { "chevron" },
                    12.,
                    self.design.muted
                ),
            ]
            .align_y(Alignment::Center),
            Some(Action::Section(index)),
            false,
        )
        .width(Fill)
        .into()
    }

    fn network_location(
        self,
        label: String,
        uri: &'a str,
        action: Option<Action>,
        mount: Option<&Path>,
        tab: &Tab,
    ) -> El<'a> {
        let active = mount.is_some_and(|mount| {
            tab.place()
                .root()
                .is_some_and(|path| path.starts_with(mount))
        });
        self.button(
            row![self.location_icon("remote"), self.ellipsized(label, uri)]
                .spacing(9)
                .align_y(Alignment::Center),
            action,
            active,
        )
        .width(Fill)
        .into()
    }

    fn volume(self, volume: &'a crate::udisks::Volume, tab: &Tab) -> El<'a> {
        let busy = self.app.volume_jobs.contains(&volume.id);
        let mounted = !volume.mount_points.is_empty();
        let active = tab.place().root().is_some_and(|path| {
            volume
                .mount_points
                .iter()
                .any(|mount| path.starts_with(mount))
        });
        let open = (!busy).then(|| Action::OpenVolume(volume.id.clone()));
        let label = self.ellipsized(
            volume.label.as_str(),
            volume.device.to_str().unwrap_or(&volume.label),
        );
        let item = self
            .button(
                row![
                    self.location_icon(if volume.removable { "usb" } else { "disk" }),
                    label
                ]
                .spacing(9)
                .align_y(Alignment::Center),
                open.clone(),
                active,
            )
            .width(Fill);
        let action = if mounted {
            self.glyph(
                "eject",
                (!busy).then(|| Action::UnmountVolume(volume.id.clone())),
                "Unmount",
                false,
            )
        } else {
            self.button(self.caption(self.tr_label("Mount")), open, false)
                .into()
        };
        row![item, action]
            .spacing(3)
            .align_y(Alignment::Center)
            .into()
    }

    fn location_icon(self, glyph_name: &'static str) -> El<'a> {
        let name = match glyph_name {
            "home" => "user-home",
            "folder" => "folder",
            "trash" => "user-trash",
            "disk" => "drive-harddisk",
            "remote" => "folder-remote",
            "usb" => "drive-removable-media-usb",
            _ => "",
        };
        if let Some(handle) = self.app.desktop.icon(name) {
            return widget::image(handle.clone())
                .width(16)
                .height(16)
                .content_fit(ContentFit::Contain)
                .into();
        }
        glyph(
            if matches!(glyph_name, "remote" | "usb") {
                "disk"
            } else {
                glyph_name
            },
            16.,
            self.design.accent,
        )
    }

    fn location(
        self,
        label: String,
        icon: &'static str,
        route: Route,
        tab: &Tab,
        remove: Option<Action>,
    ) -> El<'a> {
        let active = tab.place() == &Place::from(route.clone());
        let drop = self.dragging().and_then(|drag| match &route {
            Route::Local(path) => Some((
                Action::DropOn(path.clone()),
                Some(path.clone()),
                drag.target.as_ref() == Some(path),
            )),
            Route::Trash => Some((Action::DropTrash, None, false)),
            _ => None,
        });
        let main = self
            .button(
                row![self.location_icon(icon), one_line(label, self.size())]
                    .spacing(9)
                    .align_y(Alignment::Center),
                Some(Action::Navigate(route)),
                active || drop.as_ref().is_some_and(|(_, _, hovered)| *hovered),
            )
            .width(Fill);
        // Pendant un glissé, un emplacement reçoit ce qu'on y dépose.
        let main: El<'a> = match drop {
            Some((action, path, _)) => {
                let mut area = mouse_area(main).on_release(self.act(action));
                if let Some(path) = path {
                    area = area
                        .on_enter(self.act(Action::DropHover(path.clone())))
                        .on_exit(self.act(Action::DropLeave(path)));
                }
                area.into()
            }
            None => main.into(),
        };
        if let Some(remove) = remove {
            row![
                main,
                self.glyph(
                    "close",
                    Some(remove.clone()),
                    if matches!(remove, Action::RemoveSearch(_)) {
                        "Remove saved search"
                    } else {
                        "Remove favorite"
                    },
                    false
                )
            ]
            .align_y(Alignment::Center)
            .into()
        } else {
            main
        }
    }

    fn pane_header(self, browser: &'a Browser, pane_index: usize, tab: &'a Tab) -> El<'a> {
        let pane = &browser.panes[pane_index];
        let label = location_label(tab.place(), &self.app.roots.home, self.lang);
        let control = self.button(
            self.heading(label).wrapping(text::Wrapping::None),
            Some(Action::Pane(pane_index)),
            browser.panes.len() == 2 && browser.active == pane_index,
        );
        let mut header = row![control, Space::new().width(Fill)];
        if matches!(tab.place(), Place::Trash) {
            header = header.push(self.button(
                self.body(self.tr_label("Empty Trash")),
                (!self.app.emptying_trash()).then_some(Action::EmptyTrash),
                false,
            ));
        }
        let header = header
            .push(self.caption(match tab.place() {
                Place::Search {
                    backend: SearchBackend::Indexed,
                    ..
                } => self.tr_label("Hyprdesk index"),
                Place::Search { .. } => self.tr_label("Direct search"),
                _ => self.lang.mode(tab.mode),
            }))
            .align_y(Alignment::Center)
            .spacing(6)
            .padding([6, 10])
            .height(43.);
        if pane.tabs.len() == 1 && browser.panes.len() == 1 {
            return header.into();
        }
        let mut tabs = row![].spacing(4).align_y(Alignment::Center);
        for (index, item) in pane.tabs.iter().enumerate() {
            let label = location_label(item.place(), &self.app.roots.home, self.lang);
            let action = if browser.active == pane_index {
                Action::Tab(index)
            } else {
                Action::Pane(pane_index)
            };
            let target = self.button(
                one_line(label, self.size() - 1.).width(115),
                Some(action),
                index == pane.active,
            );
            let target =
                mouse_area(target).on_right_press(self.act(if browser.active == pane_index {
                    Action::TabMenu(index)
                } else {
                    Action::Pane(pane_index)
                }));
            let close = if browser.active == pane_index {
                Action::CloseTab(index)
            } else {
                Action::Pane(pane_index)
            };
            tabs = tabs.push(
                row![target, self.glyph("close", Some(close), "Close tab", false)]
                    .align_y(Alignment::Center),
            );
        }
        column![
            container(scrollable(tabs).horizontal())
                .padding([3, 7])
                .width(Fill),
            self.rule(),
            header,
        ]
        .into()
    }

    fn content(self, tab: &'a Tab) -> El<'a> {
        match tab.mode {
            Mode::Icons => self.grid(tab),
            Mode::List => self.list(tab, 0, false),
            Mode::Columns if matches!(tab.place(), Place::Local(_)) => self.columns(tab),
            Mode::Columns => self.list(tab, 0, false),
            Mode::Gallery => self.gallery(tab),
        }
    }

    fn slot_hint(self, slot: &Slot) -> Option<El<'a>> {
        let value = if let Some(error) = &slot.error {
            error.clone()
        } else if slot.entries.is_empty() && slot.cancel.is_some() {
            self.tr_label("Loading…").into()
        } else if slot.entries.is_empty() {
            self.tr_label(match slot.place {
                Place::Trash => "No items in the trash",
                Place::Search { .. } => "No results",
                Place::Local(_) => "This folder is empty",
            })
            .into()
        } else {
            return None;
        };
        Some(
            container(self.caption(value).align_x(alignment::Horizontal::Center))
                .center_x(Fill)
                .center_y(Fill)
                .padding(18)
                .into(),
        )
    }

    fn vscroll(self, body: impl Into<El<'a>>, tab: &'a Tab, index: usize) -> El<'a> {
        let slot = &tab.slots[index];
        let id = self.id;
        let tab = tab.id;
        let offset = slot.scroll.offset;
        let generation = slot.generation;
        let scroller = scrollable(body)
            .width(Fill)
            .height(Fill)
            .id(scroll_id(tab, index, slot.generation))
            .on_scroll(move |vp| {
                Message::Scroll(
                    id,
                    tab,
                    index,
                    generation,
                    vp.absolute_offset().y,
                    vp.bounds().size(),
                )
            });
        let scroller = sensor(scroller)
            .on_show(move |size| Message::Scroll(id, tab, index, generation, offset, size))
            .on_resize(move |size| Message::Scroll(id, tab, index, generation, offset, size));
        widget::keyed_column([(generation, scroller.into())])
            .width(Fill)
            .height(Fill)
            .into()
    }

    /// Fond restant sous les éléments, jusqu'au bas de la vue : le lasso
    /// doit pouvoir partir de là.
    fn filler(self, slot: &Slot, used: f32) -> Space {
        Space::new().height((slot.scroll.height - used).max(0.))
    }

    /// Rectangle de sélection sur le contenu défilant d'une vue.
    fn lasso(self, body: impl Into<El<'a>>, tab: &'a Tab, slot: usize) -> El<'a> {
        let id = self.id;
        let tab = tab.id;
        crate::lasso::lasso(body, move |area, done| {
            Message::Act(
                id,
                Action::Lasso {
                    tab,
                    slot,
                    area,
                    done,
                },
            )
        })
        .on_click(self.act(Action::BackgroundClick(tab)))
        .color(self.design.accent)
        .into()
    }

    fn grid(self, tab: &'a Tab) -> El<'a> {
        let slot = tab.slot();
        if let Some(hint) = self.slot_hint(slot) {
            return hint;
        }
        let edge = self.app.settings.icon_size;
        let pitch = grid_pitch(edge, self.size());
        let columns = grid_columns(slot.scroll.width, edge);
        let total = slot.entries.len().div_ceil(columns);
        let range = visible(
            total,
            pitch,
            slot.scroll.offset,
            slot.scroll.height.max(300.),
        );
        let mut rows = column![Space::new().height(range.start as f32 * pitch)].width(Fill);
        for y in range.clone() {
            let mut line = row![].width(Fill);
            for x in 0..columns {
                let index = y * columns + x;
                if let Some(entry) = slot.entries.get(index) {
                    let thumb = self.thumbnail(entry, Mode::Icons, edge);
                    let title = short(&entry.label, 22);
                    let title = self
                        .body(title)
                        .size(self.size())
                        .align_x(alignment::Horizontal::Center)
                        .wrapping(text::Wrapping::None);
                    let body =
                        container(column![thumb, title].spacing(6).align_x(Alignment::Center))
                            .padding([6, 8]);
                    line = line.push(
                        self.item(tab, 0, index, body, None, true)
                            .width(Fill)
                            .height(pitch),
                    );
                } else {
                    line = line.push(Space::new().width(Fill));
                }
            }
            rows = rows.push(line.height(pitch));
        }
        rows = rows.push(Space::new().height((total - range.end) as f32 * pitch));
        let (x, y) = GRID_PADDING;
        let used = total as f32 * pitch + 2. * y;
        let body = container(rows.push(self.filler(slot, used)))
            .width(Fill)
            .padding([y, x]);
        self.vscroll(self.lasso(body, tab, 0), tab, 0)
    }

    fn list(self, tab: &'a Tab, index: usize, compact: bool) -> El<'a> {
        let slot = &tab.slots[index];
        if let Some(hint) = self.slot_hint(slot) {
            return hint;
        }
        let pitch = list_pitch(self.size());
        let range = visible(
            slot.entries.len(),
            pitch,
            slot.scroll.offset,
            slot.scroll.height.max(300.),
        );
        let mut rows = column![Space::new().height(range.start as f32 * pitch)].width(Fill);
        let details = !compact && slot.scroll.width >= 490.;
        let dates = !compact && slot.scroll.width >= 580.;
        for i in range.clone() {
            let entry = &slot.entries[i];
            let icon = self.file_icon(Some(entry), 21.);
            let title = row![
                icon,
                self.filename(&entry.label),
                if entry.link {
                    self.caption("↗")
                } else {
                    self.caption("")
                },
            ]
            .spacing(8)
            .align_y(Alignment::Center)
            .width(Fill);
            // Le nom saisit l'élément ; les colonnes de détail sont du fond,
            // d'où part le lasso.
            let mut name = row![title]
                .width(Fill)
                .spacing(8)
                .align_y(Alignment::Center);
            if compact && entry.is_dir() {
                name = name.push(glyph("chevron", 12., self.design.muted));
            }
            let mut fields = row![].spacing(8).align_y(Alignment::Center);
            if details {
                let bytes = if entry.is_dir() {
                    "—".into()
                } else {
                    byte_size(entry.size)
                };
                fields = fields
                    .push(self.caption(bytes).width(72))
                    .push(self.caption(self.lang.kind(entry.kind)).width(75));
            }
            if dates {
                fields = fields.push(self.caption(date(entry.modified)).width(130));
            }
            let hit = container(name)
                .padding([0, 8])
                .center_y(pitch - 2.)
                .width(Fill);
            let rest = details.then(|| {
                container(fields)
                    .padding(iced::Padding {
                        right: 8.,
                        ..iced::Padding::ZERO
                    })
                    .center_y(pitch - 2.)
                    .into()
            });
            rows = rows.push(
                self.item(tab, index, i, hit, rest, false)
                    .width(Fill)
                    .height(pitch),
            );
        }
        rows = rows.push(Space::new().height((slot.entries.len() - range.end) as f32 * pitch));
        let (x, y) = LIST_PADDING;
        let used = slot.entries.len() as f32 * pitch + 2. * y;
        let body = container(rows.push(self.filler(slot, used)))
            .width(Fill)
            .padding([y, x]);
        let scroller = self.vscroll(self.lasso(body, tab, index), tab, index);
        if compact {
            return scroller;
        }
        let mut header = row![self.sort_control(tab, Sort::Name).width(Fill)].spacing(4);
        if details {
            header = header
                .push(self.sort_control(tab, Sort::Size).width(76))
                .push(self.sort_control(tab, Sort::Type).width(79));
        }
        if dates {
            header = header.push(self.sort_control(tab, Sort::Modified).width(134));
        }
        column![
            header.padding([3, 10]).align_y(Alignment::Center),
            self.rule(),
            scroller
        ]
        .height(Fill)
        .into()
    }

    fn filename(self, name: &'a str) -> El<'a> {
        self.ellipsized(name, name)
    }

    fn ellipsized(self, label: impl Into<Cow<'a, str>>, hint: &'a str) -> El<'a> {
        tooltip(
            Element::new(Filename::new(
                label,
                self.design.typography.body,
                self.size(),
                self.design.ink,
            )),
            self.panel(
                self.body(hint).wrapping(text::Wrapping::WordOrGlyph),
                self.design.raised,
                7.,
            )
            .max_width(460)
            .padding([5, 8]),
            tooltip::Position::FollowCursor,
        )
        .delay(std::time::Duration::from_millis(750))
        .padding(0)
        .into()
    }

    fn sort_control(self, tab: &Tab, sort: Sort) -> widget::Button<'a, Message> {
        let label = self.lang.sort(sort);
        let title = if tab.sort == sort {
            format!("{label} {}", if tab.descending { "↓" } else { "↑" })
        } else {
            label.into()
        };
        self.button(self.caption(title), Some(Action::Sort(sort)), false)
    }

    fn columns(self, tab: &'a Tab) -> El<'a> {
        let mut line = row![].height(Fill).spacing(5);
        for (index, slot) in tab.slots.iter().enumerate() {
            let name = location_label(&slot.place, &self.app.roots.home, self.lang);
            let header = container(self.caption(name).wrapping(text::Wrapping::None))
                .padding([7, 11])
                .width(Fill)
                .clip(true);
            let item = column![header, self.rule(), self.list(tab, index, true)].height(Fill);
            line = line.push(
                self.panel(
                    item,
                    if index == tab.active {
                        self.design.surface
                    } else {
                        self.design.background
                    },
                    7.,
                )
                .width(208)
                .height(Fill)
                .clip(true),
            );
        }
        if let Some(entry) = tab.slot().current().filter(|entry| !entry.is_dir()) {
            line = line.push(
                self.panel(
                    column![
                        container(one_line(entry.label.as_str(), self.size()))
                            .padding([7, 8])
                            .width(Fill)
                            .clip(true),
                        self.rule(),
                        self.preview(tab, 1., 0),
                    ]
                    .height(Fill),
                    self.design.background,
                    7.,
                )
                .width(255)
                .height(Fill)
                .clip(true),
            );
        }
        scrollable(container(line).padding(6))
            .horizontal()
            .id(column_scroll_id(tab.id))
            .width(Fill)
            .height(Fill)
            .into()
    }

    fn gallery(self, tab: &'a Tab) -> El<'a> {
        let slot = tab.slot();
        if let Some(hint) = self.slot_hint(slot) {
            return hint;
        }
        let width = tab.film_scroll.width.max(360.);
        let range = visible(
            slot.entries.len(),
            FILM_PITCH,
            tab.film_scroll.offset,
            width,
        );
        let mut film = row![Space::new().width(range.start as f32 * FILM_PITCH)].height(101);
        for index in range.clone() {
            let item = &slot.entries[index];
            let inner = column![
                self.thumbnail(item, Mode::Gallery, 47.),
                self.caption(short(&item.label, 14))
                    .wrapping(text::Wrapping::None),
            ]
            .spacing(5)
            .align_x(Alignment::Center);
            film = film.push(
                self.item(
                    tab,
                    0,
                    index,
                    container(inner).center_x(Fill).center_y(92.),
                    None,
                    false,
                )
                .width(FILM_PITCH)
                .height(98.),
            );
        }
        film = film.push(Space::new().width((slot.entries.len() - range.end) as f32 * FILM_PITCH));
        let id = self.id;
        let tab_id = tab.id;
        let offset = tab.film_scroll.offset;
        let generation = slot.generation;
        let scroller = scrollable(film)
            .horizontal()
            .id(film_id(tab_id))
            .width(Fill)
            .height(105)
            .on_scroll(move |view| {
                Message::Film(
                    id,
                    tab_id,
                    generation,
                    view.absolute_offset().x,
                    view.bounds().width,
                )
            });
        let scroller = sensor(scroller)
            .on_show(move |size| Message::Film(id, tab_id, generation, offset, size.width))
            .on_resize(move |size| Message::Film(id, tab_id, generation, offset, size.width));
        let scroller = widget::keyed_column([(generation, scroller.into())]).width(Fill);
        column![
            container(self.preview(tab, 1., 0))
                .width(Fill)
                .height(Fill)
                .padding(12),
            row![
                self.control("Previous item", Action::MoveCursor(-1, false)),
                Space::new().width(Fill),
                self.control("Quick Look", Action::QuickLook),
                self.control("Next item", Action::MoveCursor(1, false)),
            ]
            .padding([2, 8]),
            self.rule(),
            scroller,
        ]
        .height(Fill)
        .into()
    }

    /// Étiquette qui suit le pointeur pendant un glissé : combien
    /// d'éléments, et vers quel dossier.
    fn drag_chip(self, drag: &'a crate::browser::Drag) -> El<'a> {
        let count = drag.paths.len();
        let what = if count == 1 {
            drag.paths
                .first()
                .map_or_else(String::new, |path| display_name(path))
        } else {
            format!("{count} {}", self.tr_label("items"))
        };
        let label = match &drag.target {
            Some(target) => format!("{what} → {}", display_name(target)),
            None => what,
        };
        let chip = self
            .panel(
                row![
                    glyph(
                        if count == 1 { "file" } else { "folder" },
                        15.,
                        self.design.accent
                    ),
                    self.body(short(&label, 48)).wrapping(text::Wrapping::None),
                ]
                .spacing(7)
                .align_y(Alignment::Center),
                self.design.raised,
                8.,
            )
            .padding([5, 10]);
        container(chip)
            .padding(iced::Padding {
                left: drag.at.x + 16.,
                top: drag.at.y + 14.,
                ..iced::Padding::ZERO
            })
            .width(Fill)
            .height(Fill)
            .into()
    }

    /// Glissé en cours dans cette fenêtre (le pointeur a bougé).
    fn dragging(self) -> Option<&'a crate::browser::Drag> {
        self.app
            .browsers
            .get(&self.id)
            .and_then(|browser| browser.drag.as_ref())
            .filter(|drag| drag.active)
    }

    /// Un élément de la vue. `hit` le saisit (clic, double clic, menu,
    /// glisser-déposer) ; `rest` complète la ligne sans le saisir : le lasso
    /// part de là (colonnes de la liste). `tight` serre la carte autour de
    /// son contenu (grille) : l'espace entre les icônes est du fond.
    fn item(
        self,
        tab: &'a Tab,
        slot: usize,
        index: usize,
        hit: impl Into<El<'a>>,
        rest: Option<El<'a>>,
        tight: bool,
    ) -> widget::Container<'a, Message> {
        let item = &tab.slots[slot].entries[index];
        let selected = tab.slots[slot].selected.contains(&item.path);
        let event = |open, menu| {
            self.act(Action::Entry {
                tab: tab.id,
                slot,
                index,
                path: item.path.clone(),
                open,
                menu,
            })
        };
        let mut tile = mouse_area(hit.into())
            .on_press(event(false, false))
            .on_double_click(event(true, false))
            .on_right_press(event(false, true))
            .interaction(iced::mouse::Interaction::Pointer);
        // Un dossier reçoit ce qu'on y dépose.
        let dragging = self.dragging();
        let target = dragging.and_then(|drag| drag.target.as_ref()) == Some(&item.path);
        if dragging.is_some() && item.is_dir() && matches!(tab.slots[slot].place, Place::Local(_)) {
            tile = tile
                .on_release(self.act(Action::DropOn(item.path.clone())))
                .on_enter(self.act(Action::DropHover(item.path.clone())))
                .on_exit(self.act(Action::DropLeave(item.path.clone())));
        }
        let content: El<'a> = match rest {
            Some(rest) => row![tile, rest].align_y(Alignment::Center).into(),
            None => tile.into(),
        };
        let d = self.design;
        let mut card = container(content)
            .clip(true)
            .style(move |_| container::Style {
                background: if target {
                    Some(mix(d.selection, d.accent, 0.3).into())
                } else {
                    selected.then_some(d.selection.into())
                },
                border: Border {
                    radius: 7.0.into(),
                    color: if target {
                        d.accent
                    } else if selected {
                        mix(d.line, d.accent, 0.55)
                    } else {
                        Color::TRANSPARENT
                    },
                    width: if target { 2. } else { 1. },
                },
                ..Default::default()
            });
        if !tight {
            card = card.width(Fill).height(Fill);
        }
        let outer = container(card).padding([1, 3]);
        if tight {
            outer.center_x(Fill).center_y(Fill)
        } else {
            outer
        }
    }

    fn file_icon(self, entry: Option<&Entry>, edge: f32) -> El<'a> {
        // Même icône que le bureau hyprdesk pour le même type (MLG-515).
        let found = match entry {
            Some(entry) => self.app.desktop.entry_icon(entry),
            None => self.app.desktop.icon(crate::desktop::QUICK_LOOK_ID),
        };
        if let Some(handle) = found {
            return widget::image(handle.clone())
                .width(edge)
                .height(edge)
                .content_fit(ContentFit::Contain)
                .into();
        }
        // Rien dans le design ni le thème : l'image intégrée, la même que
        // sur le bureau (hyprdesk_files::icons::bundled).
        match entry {
            Some(entry) if entry.kind != Kind::Special => svg(svg::Handle::from_memory(
                hyprdesk_files::icons::bundled(&entry.path, entry.is_dir()),
            ))
            .width(edge)
            .height(edge)
            .into(),
            _ => file_icon(entry.map_or(Kind::File, |entry| entry.kind), edge),
        }
    }

    fn framed(self, handle: &widget::image::Handle, edge: f32) -> El<'a> {
        self.panel(
            widget::image(handle.clone())
                .width(edge)
                .height(edge)
                .content_fit(ContentFit::Contain),
            self.design.background,
            6.,
        )
        .width(edge)
        .height(edge)
        .clip(true)
        .into()
    }

    /// La vignette de Get Info : l'aperçu de l'élément courant s'il est là
    /// (celui du Coup d'œil, chargé quelle que soit la vue), sinon celle de
    /// la grille, que seules les vues Icônes et Galerie produisent.
    fn inspector_art(self, tab: &'a Tab, entry: &Entry, edge: f32) -> El<'a> {
        let image = match &tab.preview {
            Some((path, Ok(preview))) if *path == entry.path => match preview {
                Preview::Image { handle, .. } | Preview::Document { handle, .. } => Some(handle),
                Preview::Web {
                    image: Some((handle, _)),
                    ..
                }
                | Preview::Media {
                    image: Some((handle, _)),
                    ..
                } => Some(handle),
                _ => None,
            },
            _ => None,
        };
        match image {
            Some(handle) => self.framed(handle, edge),
            None => self.thumbnail(entry, Mode::Icons, edge),
        }
    }

    fn thumbnail(self, entry: &Entry, mode: Mode, edge: f32) -> El<'a> {
        let key = preview::Key::new(entry, thumb_edge(mode, self.app.settings.icon_size));
        if let Some(handle) = self.app.thumbnails.get(&key) {
            self.framed(handle, edge)
        } else {
            let art = self.file_icon(Some(entry), edge);
            if entry.link {
                stack![
                    art,
                    container(self.caption("↗"))
                        .align_right(Fill)
                        .align_bottom(Fill)
                ]
                .width(edge)
                .height(edge)
                .into()
            } else {
                art
            }
        }
    }

    fn footer(self, browser: &'a Browser) -> El<'a> {
        let tab = browser.tab();
        let slot = tab.slot();
        let mut crumbs = row![].align_y(Alignment::Center).spacing(1);
        if let Some(path) = tab.place().root() {
            let mut ancestors: Vec<_> = path.ancestors().collect();
            ancestors.reverse();
            for (position, path) in ancestors.iter().enumerate() {
                if position > 0 {
                    crumbs = crumbs.push(glyph("chevron", 11., self.design.muted));
                }
                let label = if *path == self.app.roots.home {
                    self.tr_label("Home").into()
                } else {
                    display_name(path)
                };
                crumbs = crumbs.push(self.button(
                    self.caption(label).wrapping(text::Wrapping::None),
                    Some(Action::Navigate(Route::Local(path.to_path_buf()))),
                    false,
                ));
            }
        } else {
            crumbs = crumbs.push(self.control("Trash", Action::Navigate(Route::Trash)));
        }
        let status = if let Some(status) = &browser.status {
            status.clone()
        } else if slot.cancel.is_some() {
            self.tr_label("Loading…").into()
        } else if slot.partial {
            format!(
                "{} · {} {}",
                self.tr_label("Partial results"),
                slot.entries.len(),
                self.tr_label("items")
            )
        } else if !slot.selected.is_empty() {
            format!(
                "{} {} / {}",
                slot.selected.len(),
                self.tr_label("selected"),
                slot.entries.len()
            )
        } else {
            format!("{} {}", slot.entries.len(), self.tr_label("items"))
        };
        let content = row![
            self.glyph(
                "path",
                Some(Action::EditPath),
                "Edit path",
                browser.path_input.is_some()
            ),
            scrollable(crumbs).horizontal().anchor_right().width(Fill),
        ]
        .push(self.job_strip())
        .push(
            self.caption(short(
                &status,
                if browser.size.width > 1000. { 70 } else { 35 },
            ))
            .wrapping(text::Wrapping::None),
        )
        .spacing(7)
        .align_y(Alignment::Center);
        self.panel(content, self.design.background, 9.)
            .padding([2, 6])
            .width(Fill)
            .into()
    }

    fn inspector(self, tab: &'a Tab, full: bool) -> El<'a> {
        let slot = tab.slot();
        let mut fields = column![self.heading(self.tr_label("Get Info"))]
            .spacing(11)
            .width(Fill);
        if slot.selected.len() > 1 {
            fields = fields.push(self.body(format!(
                "{} {}",
                slot.selected.len(),
                self.tr_label("selected")
            )));
        } else if let Some(entry) = slot.current() {
            if !full {
                fields = fields.push(
                    container(self.inspector_art(tab, entry, 64.))
                        .center_x(Fill)
                        .padding([5, 0]),
                );
            }
            fields = fields
                .push(self.heading(entry.label.as_str()))
                .push(self.rule());
            let path = entry
                .trash
                .as_ref()
                .map_or_else(|| entry.path.clone(), |trash| trash.original_path());
            let mut properties = vec![
                ("Type", self.lang.kind(entry.kind).into()),
                (
                    "Size",
                    if entry.is_dir() {
                        "—".into()
                    } else {
                        byte_size(entry.size)
                    },
                ),
                ("Modified", date(entry.modified)),
                ("Permissions", format!("{:04o}", entry.mode & 0o7777)),
                ("Owner", format!("UID {} · GID {}", entry.uid, entry.gid)),
                ("Path", path.display().to_string()),
            ];
            if let Some((
                _,
                Ok(Preview::Image { dimensions, .. } | Preview::Document { dimensions, .. }),
            )) = &tab.preview
            {
                properties.push(("Dimensions", format!("{} × {}", dimensions.0, dimensions.1)));
            }
            if let Some((_, Ok(Preview::Link(path)))) = &tab.preview {
                properties.push(("Link target", path.display().to_string()));
            }
            for (label, value) in properties {
                fields = fields
                    .push(column![self.caption(self.tr_label(label)), self.body(value)].spacing(3));
            }
            fields = fields.push(self.control("Quick Look", Action::QuickLook));
        } else {
            fields = fields.push(self.caption(self.tr_label("No selection")));
        }
        scrollable(fields).width(Fill).into()
    }

    fn preview(self, tab: &'a Tab, zoom: f32, turns: u8) -> El<'a> {
        let slot = tab.slot();
        let Some(entry) = slot.current() else {
            let label = if tab.reveal.is_some() || slot.cancel.is_some() {
                "Loading…"
            } else {
                "Select a file to preview it"
            };
            return container(self.caption(self.tr_label(label)))
                .center(Fill)
                .into();
        };
        let Some((_, preview)) = tab.preview.as_ref().filter(|(path, _)| path == &entry.path)
        else {
            // L'indicateur du Coup d'œil : ce qui se passe, d'après le nom.
            let label = if tab.preview_cancel.is_some() {
                use hyprdesk_preview::quicklook::Étape;
                match preview::step(entry) {
                    Étape::Chargement => "Loading…",
                    Étape::Conversion => "Rendering the preview…",
                    Étape::Bureautique => "Converting the document…",
                }
            } else {
                "Preview unavailable"
            };
            return container(self.caption(self.tr_label(label)))
                .center(Fill)
                .into();
        };
        match preview {
            Ok(Preview::Image { handle, dimensions }) => {
                self.picture(handle, *dimensions, zoom, turns)
            }
            // Une page d'un document de bureautique (MLG-463), comme une
            // image ; la note dit les pages au-delà des premières.
            Ok(Preview::Document {
                handle,
                dimensions,
                note,
                ..
            }) => self.noted(note, self.picture(handle, *dimensions, zoom, turns)),
            // Une page web rendue : toute sa largeur, sa hauteur défile.
            Ok(Preview::Web {
                image: Some((handle, _)),
                note,
                ..
            }) => self.noted(
                note,
                scrollable(
                    container(
                        widget::image(handle.clone())
                            .width(Fill)
                            .content_fit(ContentFit::Contain),
                    )
                    .padding(10),
                )
                .width(Fill)
                .height(Fill)
                .into(),
            ),
            Ok(Preview::Web {
                image: None,
                source,
                note,
            }) => self.noted(
                note,
                scrollable(
                    container(
                        text(source.as_str())
                            .size(self.size())
                            .font(self.design.typography.mono)
                            .wrapping(text::Wrapping::WordOrGlyph),
                    )
                    .width(Fill)
                    .padding(15),
                )
                .width(Fill)
                .height(Fill)
                .into(),
            ),
            Ok(Preview::Media {
                image,
                wave,
                facts,
                note,
                ..
            }) => {
                // La lecture en cours : sa dernière image prend la place de
                // la vignette (une vidéo, une pochette).
                let player = tab.player.as_ref();
                let frame = player.and_then(|p| p.frame.as_ref());
                let art: El<'a> = match (frame, image) {
                    (Some(frame), _) => container(
                        widget::image(frame.clone())
                            .content_fit(ContentFit::Contain)
                            .width(Fill)
                            .height(Fill),
                    )
                    .center(Fill)
                    .padding(10)
                    .into(),
                    (None, Some((handle, dimensions))) => {
                        self.picture(handle, *dimensions, zoom, turns)
                    }
                    (None, None) if !wave.is_empty() => {
                        container(container(self.wave(wave)).max_width(420))
                            .center(Fill)
                            .padding(16)
                            .into()
                    }
                    (None, None) => container(self.file_icon(Some(entry), 82.))
                        .center(Fill)
                        .into(),
                };
                let playing = player.is_some_and(|p| p.playing());
                let mut transport =
                    row![self.control(if playing { "Pause" } else { "Play" }, Action::Play)]
                        .spacing(10)
                        .align_y(Alignment::Center);
                if let Some(position) = player.and_then(|p| p.position()) {
                    transport = transport.push(self.caption(position));
                }
                match player.and_then(|p| p.problem()) {
                    Some(crate::player::Problem::NoLibmpv) => {
                        transport =
                            transport.push(self.caption(
                                self.tr_label("Playback unavailable: install mpv (libmpv)"),
                            ));
                    }
                    Some(crate::player::Problem::Failed(error)) => {
                        transport = transport.push(self.caption(error));
                    }
                    None => {}
                }
                let mut lines = column![transport].spacing(6).padding([0, 16]).width(Fill);
                for (label, value) in facts {
                    lines = lines.push(
                        row![
                            self.caption(self.tr_label(label)).width(110),
                            self.body(value.as_str()),
                        ]
                        .spacing(8),
                    );
                }
                self.noted(
                    note,
                    column![art, lines]
                        .spacing(8)
                        .padding(iced::Padding::ZERO.bottom(12))
                        .into(),
                )
            }
            Ok(Preview::Text(content)) | Ok(Preview::Hex { content, .. }) => {
                let title = matches!(preview, Ok(Preview::Hex { elf: true, .. }))
                    .then(|| self.caption("ELF"));
                let mut body = column![].spacing(8);
                if let Some(title) = title {
                    body = body.push(title);
                }
                body = body.push(
                    text(content.as_str())
                        .size(self.size())
                        .font(self.design.typography.mono)
                        .wrapping(text::Wrapping::WordOrGlyph),
                );
                scrollable(container(body).width(Fill).padding(15))
                    .width(Fill)
                    .height(Fill)
                    .into()
            }
            Ok(Preview::Markdown(items)) => {
                let style = widget::markdown::Settings::with_text_size(
                    self.size(),
                    self.app.theme(self.id),
                );
                let markdown = widget::markdown::view(items, style).map(|_| Message::Noop);
                scrollable(container(markdown).padding(18).width(Fill))
                    .width(Fill)
                    .height(Fill)
                    .into()
            }
            Ok(Preview::Link(path)) => container(
                column![
                    self.file_icon(Some(entry), 72.),
                    self.heading(self.tr_label("Link target")),
                    self.body(path.display().to_string()),
                ]
                .align_x(Alignment::Center)
                .spacing(10),
            )
            .center(Fill)
            .padding(16)
            .into(),
            Ok(Preview::Details) => {
                let mut body = column![
                    self.file_icon(Some(entry), 82.),
                    self.heading(entry.label.as_str()),
                    self.caption(self.lang.kind(entry.kind)),
                ]
                .spacing(10)
                .align_x(Alignment::Center);
                if let Some(occupancy) = self.occupancy(tab) {
                    body = body.push(occupancy);
                }
                scrollable(container(body).center_x(Fill).padding(16))
                    .width(Fill)
                    .height(Fill)
                    .into()
            }
            Err(error) => container(
                column![
                    self.file_icon(Some(entry), 64.),
                    self.heading(self.tr_label("Preview unavailable")),
                    self.caption(error.as_str()),
                ]
                .align_x(Alignment::Center)
                .spacing(10),
            )
            .center(Fill)
            .padding(16)
            .into(),
        }
    }

    /// L'occupation du dossier choisi (servie par hyprdesk) : total, barre
    /// empilée par catégorie et sa légende (la couleur ne porte jamais seule
    /// le sens), plus gros sous-dossiers, âge du calcul et « Actualiser ».
    fn occupancy(self, tab: &'a Tab) -> Option<El<'a>> {
        use crate::occupancy::{self as occ, Failure};
        let state = tab.occupancy.as_ref()?;
        let lang = self.lang;
        let o = match &state.result {
            None => {
                return Some(
                    self.caption(self.tr_label("Computing folder usage…"))
                        .into(),
                );
            }
            Some(Err(Failure::Failed(message))) => {
                let mut c = column![self.caption(self.tr_label("Folder usage unavailable"))]
                    .spacing(4)
                    .align_x(Alignment::Center);
                if !message.is_empty() {
                    c = c.push(self.caption(message.as_str()));
                }
                return Some(c.into());
            }
            Some(Err(Failure::Cancelled)) => return None,
            Some(Ok(o)) => o,
        };
        let d = self.design;
        let tints = occ::tints(d.accent, d.surface, d.ink);
        let least = if o.complete() {
            String::new()
        } else {
            format!("{} ", self.tr_label("at least"))
        };
        let mut c = column![self.body(format!(
            "{least}{} · {}",
            byte_size(o.size),
            occ::files(lang, o.files)
        ))]
        .spacing(8)
        .width(Fill)
        .max_width(360);
        let portions = o.portions();
        if !portions.is_empty() {
            let mut bar = row![].spacing(2).height(8).width(Fill);
            for &(i, p) in &portions {
                let color = tints[i];
                bar = bar.push(
                    container(Space::new())
                        .width(iced::Length::FillPortion(p))
                        .height(8)
                        .style(move |_| container::Style {
                            background: fill(color),
                            border: Border {
                                radius: 2.0.into(),
                                ..Default::default()
                            },
                            ..Default::default()
                        }),
                );
            }
            c = c.push(bar);
            for &(i, _) in &portions {
                let name = occ::CATEGORIES[i];
                let Some(share) = o.categories.iter().find(|s| s.category == name) else {
                    continue;
                };
                let color = tints[i];
                c = c.push(
                    row![
                        container(Space::new()).width(9).height(9).style(move |_| {
                            container::Style {
                                background: fill(color),
                                border: Border {
                                    radius: 2.0.into(),
                                    ..Default::default()
                                },
                                ..Default::default()
                            }
                        }),
                        self.caption(occ::label(lang, name)).width(Fill),
                        self.caption(format!(
                            "{} · {} · {}",
                            byte_size(share.size),
                            occ::files(lang, share.files),
                            occ::percent(share.size, o.size)
                        )),
                    ]
                    .spacing(7)
                    .align_y(Alignment::Center),
                );
            }
        }
        let largest = o.largest(3);
        if !largest.is_empty() {
            c = c.push(self.caption(self.tr_label("Largest subfolders")));
            for (name, size) in largest {
                let name = name.map_or_else(
                    || self.tr_label("Files in this folder").to_owned(),
                    str::to_owned,
                );
                let ratio = if o.size == 0 {
                    0.
                } else {
                    size as f32 / o.size as f32
                };
                let accent = d.accent;
                let track = mix(d.surface, d.ink, 0.15);
                c = c.push(
                    column![
                        row![
                            one_line(name, (self.size() - 2.).max(11.))
                                .color(d.ink)
                                .width(Fill),
                            self.caption(format!(
                                "{} · {}",
                                byte_size(size),
                                occ::percent(size, o.size)
                            )),
                        ]
                        .spacing(7),
                        widget::progress_bar(0.0..=1.0, ratio)
                            .girth(4)
                            .style(move |_| widget::progress_bar::Style {
                                background: iced::Background::Color(track),
                                bar: iced::Background::Color(accent),
                                border: Border {
                                    radius: 2.0.into(),
                                    ..Default::default()
                                },
                            }),
                    ]
                    .spacing(3),
                );
            }
        }
        let mut foot = row![
            self.caption(occ::age(lang, occ::now(), o.computed))
                .width(Fill)
        ]
        .spacing(8)
        .align_y(Alignment::Center);
        foot = if state.busy {
            foot.push(self.caption(self.tr_label("Updating…")))
        } else {
            foot.push(self.control("Refresh", Action::RefreshOccupancy))
        };
        c = c.push(foot);
        Some(c.into())
    }

    /// Une image à sa place dans l'aperçu : ajustée, ou agrandie et
    /// défilante (`zoom`), tournée de `turns` quarts de tour.
    fn picture(
        self,
        handle: &widget::image::Handle,
        dimensions: (u32, u32),
        zoom: f32,
        turns: u8,
    ) -> El<'a> {
        let rotation = Rotation::Solid(Radians(turns as f32 * std::f32::consts::FRAC_PI_2));
        let image = widget::image(handle.clone())
            .rotation(rotation)
            .content_fit(ContentFit::Contain);
        if zoom > 1. {
            scrollable(
                container(
                    image
                        .width((dimensions.0 as f32 * zoom).min(4800.))
                        .height((dimensions.1 as f32 * zoom).min(4800.)),
                )
                .padding(12),
            )
            .direction(scrollable::Direction::Both {
                vertical: scrollable::Scrollbar::new(),
                horizontal: scrollable::Scrollbar::new(),
            })
            .width(Fill)
            .height(Fill)
            .into()
        } else {
            container(image.width(Fill).height(Fill))
                .center(Fill)
                .padding(10)
                .clip(true)
                .into()
        }
    }

    /// Un aperçu et, au-dessus, la note du rendu commun (outil absent, pages
    /// au-delà des premières, page longue).
    fn noted(self, note: &'a Option<String>, body: El<'a>) -> El<'a> {
        match note {
            Some(note) => column![
                container(self.caption(note.as_str()))
                    .padding([8, 14])
                    .width(Fill),
                body
            ]
            .height(Fill)
            .into(),
            None => body,
        }
    }

    /// La forme d'onde d'un son sans pochette : ses crêtes en barres, à
    /// l'accent du thème.
    fn wave(self, wave: &[f32]) -> El<'a> {
        const HEIGHT: f32 = 72.;
        let color = self.design.accent;
        let mut bars = row![]
            .spacing(1)
            .height(HEIGHT)
            .width(Fill)
            .align_y(Alignment::Center);
        for &peak in wave {
            bars = bars.push(
                container(Space::new())
                    .width(Fill)
                    .height((peak.clamp(0., 1.) * HEIGHT).max(2.))
                    .style(move |_| container::Style {
                        background: fill(color),
                        border: Border {
                            radius: 1.0.into(),
                            ..Default::default()
                        },
                        ..Default::default()
                    }),
            );
        }
        bars.into()
    }

    fn quicklook(self, look: &'a Look) -> El<'a> {
        let Some(browser) = self.app.browsers.get(&look.browser) else {
            return Space::new().into();
        };
        let tab = browser.tab();
        let entry = tab.slot().current();
        let title = entry.map_or_else(|| self.tr_label("Quick Look"), |entry| entry.label.as_str());
        let image = matches!(
            tab.preview,
            Some((_, Ok(Preview::Image { .. } | Preview::Document { .. })))
        );
        // Un document de bureautique (MLG-463) : ses premières pages rendues.
        let document = match &tab.preview {
            Some((_, Ok(Preview::Document { page, pages, .. }))) => Some((*page, *pages)),
            _ => None,
        };
        let mut controls = row![
            self.glyph("left", Some(Action::LookStep(-1)), "Previous item", false),
            self.glyph("right", Some(Action::LookStep(1)), "Next item", false),
            Space::new().width(Fill),
        ]
        .spacing(4)
        .align_y(Alignment::Center);
        if image {
            controls = controls
                .push(self.glyph("minus", Some(Action::Zoom(-0.25)), "Zoom out", false))
                .push(self.control("Fit", Action::Zoom(0.)))
                .push(self.glyph("plus", Some(Action::Zoom(0.25)), "Zoom in", false))
                .push(self.control("Rotate", Action::Rotate));
        }
        if document.is_some() || entry.is_some_and(|entry| entry.kind == Kind::Pdf && !entry.link) {
            let page = document.map_or(tab.preview_page, |(page, _)| page);
            let more = document.is_none_or(|(page, pages)| page < pages);
            controls = controls
                .push(self.glyph(
                    "left",
                    (page > 1).then_some(Action::PreviewPage(-1)),
                    "Previous page",
                    false,
                ))
                .push(self.caption(format!("{} {page}", self.tr_label("Page"))))
                .push(self.glyph(
                    "right",
                    more.then_some(Action::PreviewPage(1)),
                    "Next page",
                    false,
                ));
        }
        controls = controls.push(self.control("Fullscreen", Action::Fullscreen));
        let header = row![
            self.file_icon(entry, 29.),
            column![
                one_line(title, self.size() + 3.),
                self.caption(entry.map_or_else(String::new, |e| {
                    format!("{} · {}", self.lang.kind(e.kind), byte_size(e.size))
                }))
            ]
            .spacing(3)
            .width(Fill),
            self.control("Close", Action::Dismiss),
        ]
        .spacing(10)
        .align_y(Alignment::Center)
        .padding([9, 12]);
        self.panel(
            column![
                header,
                self.rule(),
                self.preview(tab, look.zoom, look.turns),
                self.rule(),
                controls.padding([5, 9])
            ]
            .height(Fill),
            self.design.surface,
            13.,
        )
        .width(Fill)
        .height(Fill)
        .into()
    }

    fn dialog(self, browser: &'a Browser, dialog: &'a Dialog) -> El<'a> {
        let tab = browser.tab();
        let mut content = column![].spacing(9).width(Fill);
        let title = match dialog {
            Dialog::Actions | Dialog::Context { .. } => {
                content = content.push(self.actions(browser));
                "Actions"
            }
            Dialog::Admin(admin) => {
                content = content.push(self.admin(admin));
                "Administrator rights"
            }
            Dialog::Jobs => {
                content = content.push(self.jobs());
                "Operations"
            }
            Dialog::Settings => {
                content = content.push(self.settings());
                "Settings"
            }
            Dialog::Plugins => {
                content = content.push(self.plugins(browser));
                "Plugins"
            }
            Dialog::Backup => {
                content = content.push(self.backup(browser));
                "Backup"
            }
            Dialog::TimeMachine(timeline) => {
                content = content.push(self.time_machine(timeline));
                "Time Machine (Backup)"
            }
            Dialog::Connect(form) => {
                content = content.push(self.connection(browser, form));
                "Connect to server"
            }
            Dialog::Tour(step) => {
                content = content.push(self.tour(*step));
                "Guided tour"
            }

            Dialog::Palette(value) => {
                content = content.push(
                    text_input(self.tr_label("Search actions"), value)
                        .id(input_id(self.id, "palette"))
                        .on_input(move |value| self.act(Action::PaletteInput(value)))
                        .on_submit(self.act(Action::PaletteSubmit))
                        .padding(8)
                        .size(self.size()),
                );
                for (label, action) in palette_actions(self.lang, value).into_iter().take(9) {
                    content = content.push(
                        self.button(self.body(label), Some(action), false)
                            .width(Fill),
                    );
                }
                "Command palette"
            }
            Dialog::Text { command, value } => {
                let title = match command {
                    TextCommand::Folder => "Create folder",
                    TextCommand::File => "Create file",
                    TextCommand::Rename => "Rename",
                    TextCommand::SaveSearch => "Save search",
                    TextCommand::Compress => "Compress",
                };
                let valid = match command {
                    TextCommand::SaveSearch => !value.trim().is_empty(),
                    TextCommand::Compress => {
                        valid_name(value) && crate::archive::format_of(value).is_some()
                    }
                    _ => valid_name(value),
                };
                content = content.push(
                    text_input(self.tr_label("Name"), value)
                        .id(input_id(self.id, "form"))
                        .on_input(move |value| self.act(Action::FormInput(value)))
                        .on_submit(self.act(Action::SubmitForm))
                        .padding(8)
                        .size(self.size()),
                );
                if matches!(command, TextCommand::Compress) {
                    // Le format suit l'extension ; les boutons la changent.
                    let current = crate::archive::format_of(value);
                    let mut formats = row![].spacing(4);
                    for format in crate::archive::writable() {
                        formats = formats.push(self.button(
                            self.body(format),
                            Some(Action::ArchiveFormat(format)),
                            current == Some(format),
                        ));
                    }
                    content = content.push(formats.wrap());
                }
                content = content.push(
                    row![
                        Space::new().width(Fill),
                        self.control("Cancel", Action::Dismiss),
                        self.button(
                            self.body(self.tr_label(if matches!(command, TextCommand::Compress) {
                                "Compress"
                            } else {
                                "Save"
                            })),
                            valid.then_some(Action::SubmitForm),
                            true
                        ),
                    ]
                    .spacing(6),
                );
                if let Some(status) = &browser.status {
                    content = content.push(self.caption(status.as_str()).color(self.design.danger));
                }
                title
            }
            Dialog::OpenWith {
                paths,
                mimes,
                filter,
                always,
            } => {
                let what = match paths.as_slice() {
                    [one] => display_name(one),
                    many => format!("{} {}", many.len(), self.tr_label("items")),
                };
                content = content.push(self.caption(what)).push(
                    text_input(self.tr_label("Search applications"), filter)
                        .id(input_id(self.id, "open-with"))
                        .on_input(move |value| self.act(Action::OpenWithFilter(value)))
                        .padding(8)
                        .size(self.size()),
                );
                let needle = filter.trim().to_lowercase();
                let wanted = |app: &crate::apps::DesktopApp| {
                    needle.is_empty()
                        || app.name.to_lowercase().contains(&needle)
                        || app.id.to_lowercase().contains(&needle)
                };
                let recommended: Vec<_> = self
                    .app
                    .apps
                    .for_mimes(mimes)
                    .into_iter()
                    .filter(|app| wanted(app))
                    .collect();
                let others: Vec<_> = self
                    .app
                    .apps
                    .visible()
                    .filter(|app| wanted(app) && !recommended.iter().any(|r| r.id == app.id))
                    .collect();
                let line = |app: &'a crate::apps::DesktopApp, default: bool| {
                    let mut label = row![self.body(app.name.as_str()), Space::new().width(Fill)]
                        .spacing(8)
                        .align_y(Alignment::Center);
                    if default {
                        label = label.push(self.caption(self.tr_label("Default")));
                    }
                    self.button(label, Some(Action::OpenWith(app.id.clone())), false)
                        .width(Fill)
                };
                if !recommended.is_empty() {
                    content = content.push(self.caption(self.tr_label("Recommended applications")));
                    let first = needle
                        .is_empty()
                        .then(|| self.app.apps.for_mimes(mimes).first().map(|a| a.id.clone()))
                        .flatten();
                    for app in &recommended {
                        content =
                            content.push(line(app, first.as_deref() == Some(app.id.as_str())));
                    }
                }
                if !others.is_empty() {
                    content = content.push(self.caption(self.tr_label("Other applications")));
                    for app in &others {
                        content = content.push(line(app, false));
                    }
                }
                if recommended.is_empty() && others.is_empty() {
                    content = content.push(self.caption(self.tr_label("No application found")));
                }
                if !mimes.is_empty() {
                    content = content.push(self.rule()).push(
                        toggler(*always)
                            .label(self.tr_label("Always use for this file type"))
                            .on_toggle(move |value| self.act(Action::OpenWithAlways(value)))
                            .text_size(self.size()),
                    );
                }
                "Open with"
            }
            Dialog::Transfer {
                sources,
                destination,
                cut,
            } => {
                content = content
                    .push(self.body(format!(
                        "{} {} · {}",
                        sources.len(),
                        self.tr_label("items"),
                        self.tr_label(if *cut { "Cut" } else { "Copy" })
                    )))
                    .push(self.caption(destination.display().to_string()))
                    .push(self.rule())
                    .push(self.caption(self.tr_label("If a name already exists")))
                    .push(
                        row![
                            self.control("Stop on conflict", Action::Transfer(Collision::Stop)),
                            self.control("Skip conflicts", Action::Transfer(Collision::Skip)),
                            self.button(
                                self.body(self.tr_label("Keep both")),
                                Some(Action::Transfer(Collision::KeepBoth)),
                                true
                            ),
                        ]
                        .spacing(4)
                        .wrap(),
                    );
                "Copy or move files"
            }
            Dialog::EmptyTrash { items: None, .. } => {
                content = content.push(self.caption(self.tr_label("Loading…")));
                "Empty Trash"
            }
            Dialog::Purge(_) | Dialog::Erase(_) | Dialog::EmptyTrash { items: Some(_), .. } => {
                let (count, warning, action) = match dialog {
                    Dialog::Purge(items) => (
                        items.len(),
                        "This permanently deletes the selected items from the Trash.",
                        "Delete permanently",
                    ),
                    Dialog::Erase(paths) => (
                        paths.len(),
                        "This permanently deletes the selected files and folders.",
                        "Delete permanently",
                    ),
                    Dialog::EmptyTrash {
                        items: Some(items), ..
                    } => (
                        items.len(),
                        "This permanently deletes these items from the Trash.",
                        "Empty Trash",
                    ),
                    _ => unreachable!(),
                };
                content = content
                    .push(self.body(self.tr_label(warning)))
                    .push(self.caption(format!(
                        "{count} {} · {}",
                        self.tr_label("items"),
                        self.tr_label("You cannot undo this operation.")
                    )))
                    .push(
                        row![
                            Space::new().width(Fill),
                            self.control("Cancel", Action::Dismiss),
                            self.button(
                                self.body(self.tr_label(action)).color(self.design.danger),
                                Some(Action::ConfirmPurge),
                                true
                            ),
                        ]
                        .spacing(6),
                    );
                action
            }
            Dialog::Tags {
                value,
                common,
                rename,
            } => {
                if let Some(common) = common {
                    if rename.is_none() {
                        for tag in &self.app.settings.tags {
                            let selected = common.contains(&tag.id);
                            let color = tag_color(&tag.color, self.design.accent);
                            let action = (!tab.slot().selected.is_empty())
                                .then(|| Action::ToggleTag(tag.id.clone()));
                            let control = self
                                .button(
                                    row![
                                        self.body("●").color(color),
                                        self.body(tag.name.as_str()),
                                        Space::new().width(Fill),
                                        self.caption(if selected { "✓" } else { "" }),
                                    ]
                                    .spacing(8)
                                    .align_y(Alignment::Center),
                                    action,
                                    selected,
                                )
                                .width(Fill);
                            content = content.push(
                                row![
                                    control,
                                    self.control("Rename", Action::RenameTag(tag.id.clone())),
                                    self.glyph(
                                        "close",
                                        Some(Action::RemoveTag(tag.id.clone())),
                                        "Remove tag",
                                        false
                                    ),
                                ]
                                .align_y(Alignment::Center),
                            );
                        }
                    }
                    content = content.push(
                        row![
                            text_input(self.tr_label("Tag name"), value)
                                .id(input_id(self.id, "tag"))
                                .on_input(move |value| self.act(Action::TagInput(value)))
                                .on_submit(self.act(Action::SaveTag))
                                .padding(8)
                                .size(self.size()),
                            self.control(
                                if rename.is_some() {
                                    "Save"
                                } else {
                                    "Create tag"
                                },
                                Action::SaveTag
                            ),
                        ]
                        .spacing(6)
                        .align_y(Alignment::Center),
                    );
                    if let Some(status) = &browser.status {
                        content =
                            content.push(self.caption(status.as_str()).color(self.design.danger));
                    }
                } else {
                    content = content.push(self.caption(self.tr_label("Loading…")));
                }
                "Tags"
            }
            Dialog::Properties => {
                content = content.push(self.inspector(tab, true));
                "Get Info"
            }
        };
        let heading = row![
            self.heading(self.tr_label(title)),
            Space::new().width(Fill),
            self.glyph(
                "close",
                (!matches!(dialog, Dialog::TimeMachine(timeline) if timeline.busy == Some(crate::backup::Work::Restore)))
                    .then_some(Action::Dismiss),
                "Close",
                false,
            ),
        ]
        .align_y(Alignment::Center);
        let body = column![
            heading,
            self.rule(),
            scrollable(content.padding(2)).width(Fill)
        ]
        .spacing(12);
        self.panel(body, self.design.raised, 15.)
            .padding(16)
            .width(Fill)
            .max_width(500)
            .max_height((browser.size.height - 45.).clamp(330., 600.))
            .into()
    }

    fn actions(self, browser: &'a Browser) -> El<'a> {
        let tab = browser.tab();
        let slot = tab.slot();
        let trash = matches!(tab.place(), Place::Trash);
        let local = matches!(tab.place(), Place::Local(_));
        let mut actions: Vec<(&'static str, Action)> = Vec::new();
        if !slot.selected.is_empty() {
            actions.extend([
                ("Open", Action::OpenSelected),
                ("Quick Look", Action::QuickLook),
                ("Get Info", Action::Properties),
                ("Copy path", Action::CopyPath),
            ]);
            if trash {
                actions.extend([
                    ("Restore", Action::Restore),
                    ("Delete permanently", Action::Purge),
                ]);
            } else {
                if self.app.settings.plugins.backup && self.app.backup_available {
                    actions.push(("Time Machine (Backup)", Action::TimeMachine));
                    actions.push(("Add to Hyprdesk backup", Action::AddToBackup));
                }
                if slot.current().is_some_and(|entry| entry.is_dir()) {
                    actions.extend([
                        ("Open in new tab", Action::OpenSelectedTab),
                        ("Open in new window", Action::OpenSelectedWindow),
                    ]);
                }
                actions.extend([
                    ("Copy", Action::Copy(false)),
                    ("Cut", Action::Copy(true)),
                    ("Move to Trash", Action::Trash),
                    ("Tags", Action::Tags),
                ]);
                if slot.selected.len() == 1 {
                    actions.push(("Rename", Action::Form(TextCommand::Rename)));
                    if local {
                        actions.extend([
                            ("Create symbolic link", Action::Link(true)),
                            ("Create hard link", Action::Link(false)),
                        ]);
                    }
                }
                if local {
                    actions.push(("Duplicate", Action::Duplicate));
                    actions.push(("Compress…", Action::Form(TextCommand::Compress)));
                    if slot.entries.iter().any(|entry| {
                        slot.selected.contains(&entry.path)
                            && !entry.is_dir()
                            && crate::archive::is_archive(&entry.path)
                    }) {
                        actions.push(("Extract here", Action::Extract));
                    }
                }
                actions.push(("Open with…", Action::OpenWithDialog));
                if browser.panes.len() == 2 {
                    actions.extend([
                        ("Copy to other pane", Action::OtherPane(false)),
                        ("Move to other pane", Action::OtherPane(true)),
                    ]);
                }
            }
        }
        if local {
            actions.extend([
                ("Create folder", Action::Form(TextCommand::Folder)),
                ("Create file", Action::Form(TextCommand::File)),
                ("Open in terminal", Action::Terminal),
                ("Add to favorites", Action::AddFavorite),
            ]);
            if self.app.can_paste() {
                actions.push(("Paste", Action::Paste));
            }
        }
        if trash && !self.app.emptying_trash() {
            actions.push(("Empty Trash", Action::EmptyTrash));
        }
        if matches!(tab.place(), Place::Search { .. }) {
            actions.push(("Save search", Action::SaveSearch));
            if let Some(root) = tab.place().root() {
                actions.push((
                    "Clear search",
                    Action::Navigate(Route::Local(root.to_owned())),
                ));
            }
        }
        if !self.app.undo.is_empty() {
            actions.push(("Undo", Action::Undo));
        }
        actions.extend([
            ("Refresh", Action::Reload),
            ("New window", Action::NewWindow),
            ("New tab", Action::NewTab),
            ("Duplicate tab", Action::DuplicateTab),
            ("Split view", Action::Split),
            (
                if self.app.settings.show_hidden {
                    "Hide hidden files"
                } else {
                    "Show hidden files"
                },
                Action::Hidden,
            ),
            (
                if self.app.settings.sidebar {
                    "Hide sidebar"
                } else {
                    "Show sidebar"
                },
                Action::Sidebar,
            ),
            (
                if self.app.settings.inspector {
                    "Hide inspector"
                } else {
                    "Show inspector"
                },
                Action::Inspector,
            ),
            ("Operations", Action::Jobs),
            ("Tags", Action::Tags),
            ("Command palette", Action::Palette),
            ("Settings", Action::Settings),
            ("Plugins", Action::Plugins),
            ("Guided tour", Action::Tour),
        ]);
        if !browser.pane().closed.is_empty() {
            actions.push(("Reopen closed tab", Action::ReopenTab));
        }
        if browser.pane().tabs.len() > 1 {
            actions.push(("Detach tab", Action::DetachTab));
        }
        let mut values = column![].spacing(3);
        for entries in actions.chunks(2) {
            let mut line = row![].width(Fill).spacing(4);
            for (label, action) in entries {
                line = line.push(self.control(label, action.clone()).width(Fill).padding(8));
            }
            if entries.len() == 1 {
                line = line.push(Space::new().width(Fill));
            }
            values = values.push(line);
        }
        let mut sorting = row![self.caption(self.tr_label("Sort"))]
            .spacing(4)
            .align_y(Alignment::Center);
        for sort in Sort::ALL {
            sorting = sorting.push(self.sort_control(tab, sort));
        }
        column![values, self.rule(), sorting.wrap()]
            .spacing(7)
            .into()
    }

    /// Menu contextuel : une liste verticale sous le pointeur, au-dessus de
    /// la fenêtre. Un clic hors du menu le ferme.
    fn context_menu(
        self,
        base: El<'a>,
        browser: &'a Browser,
        at: iced::Point,
        menu: Menu,
    ) -> El<'a> {
        let groups: Vec<Vec<MenuItem>> = self
            .menu_groups(browser, menu)
            .into_iter()
            .filter(|group| !group.is_empty())
            .collect();
        let d = self.design;
        let size = self.size();
        let mut list = column![].spacing(1).width(Fill);
        let (mut rows, mut rules) = (0_usize, 0_usize);
        for (index, group) in groups.into_iter().enumerate() {
            if index > 0 {
                list = list.push(container(self.rule()).padding([4, 6]));
                rules += 1;
            }
            for (label, hint, action, danger) in group {
                rows += 1;
                let label: Cow<'static, str> = match label {
                    Cow::Borrowed(label) => Cow::Borrowed(self.tr_label(label)),
                    owned => owned,
                };
                let mut line = row![
                    text(label)
                        .size(size)
                        .font(d.typography.body)
                        .color(if danger { d.danger } else { d.ink })
                        .width(Fill)
                        .wrapping(text::Wrapping::None)
                ]
                .spacing(18)
                .align_y(Alignment::Center);
                if let Some(hint) = hint {
                    line = line.push(self.caption(hint).wrapping(text::Wrapping::None));
                }
                list = list.push(
                    self.button(line, Some(action), false)
                        .padding([5, 10])
                        .width(Fill),
                );
            }
        }
        // Place du menu : sous le pointeur, ramené dans la fenêtre ; ouvert
        // vers le haut quand il déborderait en bas.
        const WIDTH: f32 = 260.;
        const MARGIN: f32 = 6.;
        let window = browser.size;
        let height = rows as f32 * (size * 1.35 + 11.) + rules as f32 * 9. + 12.;
        let room = (window.height - 2. * MARGIN).max(80.);
        let height = height.min(room);
        let x = at.x.min(window.width - WIDTH - MARGIN).max(MARGIN);
        let y = if at.y + height > window.height - MARGIN {
            (at.y - height).max(MARGIN)
        } else {
            at.y
        };
        let panel = self
            .panel(
                scrollable(list)
                    .direction(scrollable::Direction::Vertical(
                        scrollable::Scrollbar::new().width(4).scroller_width(4),
                    ))
                    .height(iced::Length::Shrink),
                d.raised,
                9.,
            )
            .padding(5)
            .width(WIDTH)
            .max_height(room);
        let placed = container(opaque(panel))
            .padding(iced::Padding {
                top: y,
                left: x,
                right: 0.,
                bottom: 0.,
            })
            .width(Fill)
            .height(Fill);
        let dismiss = mouse_area(Space::new().width(Fill).height(Fill))
            .on_press(self.act(Action::Dismiss))
            .on_right_press(self.act(Action::Dismiss));
        stack![base, opaque(dismiss), placed].into()
    }

    /// Entrées du menu contextuel, par groupes séparés d'un trait.
    fn menu_groups(self, browser: &'a Browser, menu: Menu) -> Vec<Vec<MenuItem>> {
        let tab = browser.tab();
        let slot = tab.slot();
        let place = tab.place();
        let trash = matches!(place, Place::Trash);
        let local = matches!(place, Place::Local(_));
        let paste = local && self.app.can_paste();
        let item = |label: &'static str, hint, action| (Cow::Borrowed(label), hint, action, false);
        match menu {
            Menu::Tab(index) => {
                let pane = browser.pane();
                let mut tabs = vec![
                    item("New tab", self.keys(Command::NewTab), Action::NewTab),
                    item("Duplicate tab", None, Action::DuplicateTab),
                ];
                if pane.tabs.len() > 1 {
                    tabs.push(item("Detach tab", None, Action::DetachTab));
                }
                if !pane.closed.is_empty() {
                    tabs.push(item(
                        "Reopen closed tab",
                        self.keys(Command::ReopenTab),
                        Action::ReopenTab,
                    ));
                }
                vec![
                    tabs,
                    vec![
                        item(
                            "New window",
                            self.keys(Command::NewWindow),
                            Action::NewWindow,
                        ),
                        item("Split view", self.keys(Command::Split), Action::Split),
                    ],
                    vec![item(
                        "Close tab",
                        self.keys(Command::CloseTab),
                        Action::CloseTab(index),
                    )],
                ]
            }
            Menu::Items if !slot.selected.is_empty() && trash => vec![
                vec![
                    item(
                        "Quick Look",
                        self.keys(Command::QuickLook),
                        Action::QuickLook,
                    ),
                    item(
                        "Get Info",
                        self.keys(Command::Properties),
                        Action::Properties,
                    ),
                ],
                vec![
                    item("Restore", None, Action::Restore),
                    (
                        "Delete permanently".into(),
                        self.keys(Command::Erase),
                        Action::Purge,
                        true,
                    ),
                ],
            ],
            Menu::Items if !slot.selected.is_empty() => {
                let single = slot.selected.len() == 1;
                let folder = slot.current().is_some_and(|entry| entry.is_dir());
                let mut open = vec![item("Open", self.keys(Command::Open), Action::OpenSelected)];
                if folder {
                    open.push(item("Open in new tab", None, Action::OpenSelectedTab));
                    open.push(item("Open in new window", None, Action::OpenSelectedWindow));
                }
                // Applications qui ouvrent tous les types choisis (MLG-564) :
                // trois au plus (deux pour un dossier), l'application par défaut écartée pour un
                // fichier (« Ouvrir » la lance déjà), HyprFiles écarté pour
                // un dossier.
                let mimes = crate::app::selection_mimes(browser);
                let apps = self.app.apps.for_mimes(&mimes);
                let skip_default = !folder && !apps.is_empty();
                for app in apps
                    .iter()
                    .skip(usize::from(skip_default))
                    .filter(|app| app.id != crate::desktop::APP_ID)
                    .take(if folder { 2 } else { 3 })
                {
                    open.push((
                        Cow::Owned(format!("{} {}", self.tr_label("Open with"), app.name)),
                        None,
                        Action::OpenWith(app.id.clone()),
                        false,
                    ));
                }
                if !trash {
                    open.push(item("Open with…", None, Action::OpenWithDialog));
                }
                open.push(item(
                    "Quick Look",
                    self.keys(Command::QuickLook),
                    Action::QuickLook,
                ));
                let mut edit = vec![
                    item("Cut", self.keys(Command::Cut), Action::Copy(true)),
                    item("Copy", self.keys(Command::Copy), Action::Copy(false)),
                ];
                if paste {
                    edit.push(item("Paste", self.keys(Command::Paste), Action::Paste));
                }
                if local {
                    edit.push(item(
                        "Duplicate",
                        self.keys(Command::Duplicate),
                        Action::Duplicate,
                    ));
                }
                if single {
                    edit.push(item(
                        "Rename",
                        self.keys(Command::Rename),
                        Action::Form(TextCommand::Rename),
                    ));
                }
                if browser.panes.len() == 2 {
                    edit.push(item("Copy to other pane", None, Action::OtherPane(false)));
                    edit.push(item("Move to other pane", None, Action::OtherPane(true)));
                }
                let mut more = vec![
                    item("Tags", None, Action::Tags),
                    item("Copy path", None, Action::CopyPath),
                ];
                if single && local {
                    more.push(item("Create symbolic link", None, Action::Link(true)));
                    more.push(item("Create hard link", None, Action::Link(false)));
                }
                let mut archive = Vec::new();
                if local {
                    archive.push(item("Compress…", None, Action::Form(TextCommand::Compress)));
                    let archives = slot.entries.iter().any(|entry| {
                        slot.selected.contains(&entry.path)
                            && !entry.is_dir()
                            && crate::archive::is_archive(&entry.path)
                    });
                    if archives {
                        archive.push(item("Extract here", None, Action::Extract));
                    }
                }
                let mut backup = Vec::new();
                if self.app.settings.plugins.backup && self.app.backup_available {
                    backup.push(item("Time Machine (Backup)", None, Action::TimeMachine));
                    backup.push(item("Add to Hyprdesk backup", None, Action::AddToBackup));
                }
                vec![
                    open,
                    edit,
                    archive,
                    more,
                    backup,
                    vec![(
                        "Move to Trash".into(),
                        self.keys(Command::Trash),
                        Action::Trash,
                        true,
                    )],
                    vec![item(
                        "Get Info",
                        self.keys(Command::Properties),
                        Action::Properties,
                    )],
                ]
            }
            Menu::Items | Menu::Folder => {
                let mut create = Vec::new();
                if local {
                    create.push(item(
                        "Create folder",
                        self.keys(Command::NewFolder),
                        Action::Form(TextCommand::Folder),
                    ));
                    create.push(item("Create file", None, Action::Form(TextCommand::File)));
                }
                let mut edit = Vec::new();
                if paste {
                    edit.push(item("Paste", self.keys(Command::Paste), Action::Paste));
                }
                if !self.app.undo.is_empty() {
                    edit.push(item("Undo", self.keys(Command::Undo), Action::Undo));
                }
                edit.push(item(
                    "Select all",
                    self.keys(Command::SelectAll),
                    Action::SelectAll,
                ));
                let mut place_items = Vec::new();
                if local {
                    place_items.push(item("Open in terminal", None, Action::Terminal));
                    place_items.push(item(
                        "Add to favorites",
                        self.keys(Command::Favorite),
                        Action::AddFavorite,
                    ));
                }
                if trash && !self.app.emptying_trash() {
                    place_items.push((
                        "Empty Trash".into(),
                        self.keys(Command::EmptyTrash),
                        Action::EmptyTrash,
                        true,
                    ));
                }
                if matches!(place, Place::Search { .. }) {
                    place_items.push(item("Save search", None, Action::SaveSearch));
                    if let Some(root) = place.root() {
                        place_items.push(item(
                            "Clear search",
                            None,
                            Action::Navigate(Route::Local(root.to_owned())),
                        ));
                    }
                }
                let sorting = Sort::ALL
                    .into_iter()
                    .map(|sort| {
                        let label = match (tab.sort == sort, tab.descending) {
                            (true, true) => self.sort_label(sort, "↓"),
                            (true, false) => self.sort_label(sort, "↑"),
                            _ => self.lang.sort(sort),
                        };
                        item(label, None, Action::Sort(sort))
                    })
                    .collect();
                vec![
                    create,
                    edit,
                    place_items,
                    sorting,
                    vec![
                        item(
                            if self.app.settings.show_hidden {
                                "Hide hidden files"
                            } else {
                                "Show hidden files"
                            },
                            self.keys(Command::Hidden),
                            Action::Hidden,
                        ),
                        item("Refresh", self.keys(Command::Reload), Action::Reload),
                    ],
                ]
            }
        }
    }

    /// Libellé d'un tri actif, avec son sens.
    fn sort_label(self, sort: Sort, arrow: &'static str) -> &'static str {
        // Huit libellés au plus : gardés une fois pour toutes.
        use std::{collections::HashMap, sync::Mutex};
        static LABELS: Mutex<Option<HashMap<String, &'static str>>> = Mutex::new(None);
        let key = format!("{} {arrow}", self.lang.sort(sort));
        let mut labels = LABELS.lock().unwrap_or_else(|e| e.into_inner());
        labels
            .get_or_insert_with(HashMap::new)
            .entry(key.clone())
            .or_insert_with(|| Box::leak(key.into_boxed_str()))
    }

    /// Mot de passe pour reprendre en administrateur une opération refusée.
    fn admin(self, admin: &'a Admin) -> El<'a> {
        let operation = &admin.retry.operation;
        let subject = operation.subject().display().to_string();
        let count = operation.len();
        let mut content = column![].spacing(9).width(Fill);
        let reason = if admin.retry.from_trash {
            self.tr_label(
                "The trash can't take these items without administrator rights. Delete them permanently instead?",
            )
        } else {
            self.tr_label("This operation needs administrator rights.")
        };
        content = content.push(self.body(reason));
        content = content.push(
            self.caption(if count > 1 {
                format!("{subject} (+{})", count - 1)
            } else {
                subject
            })
            .wrapping(text::Wrapping::WordOrGlyph),
        );
        content = content.push(
            text_input(self.tr_label("Password"), admin.password.get())
                .id(input_id(self.id, "admin"))
                .on_input_maybe((!admin.busy).then_some(move |password| {
                    self.act(Action::AdminPassword(crate::backend::Password::new(
                        password,
                    )))
                }))
                .on_submit(self.act(Action::SubmitAdmin))
                .secure(true)
                .padding(8)
                .size(self.size())
                .font(self.design.typography.body),
        );
        if let Some(error) = &admin.error {
            content = content.push(self.body(error.as_str()).color(self.design.danger));
        }
        if admin.busy {
            content = content.push(self.caption(self.tr_label("Working…")));
        }
        let confirm = if admin.retry.from_trash {
            "Delete permanently"
        } else {
            "Authenticate"
        };
        content
            .push(
                row![
                    Space::new().width(Fill),
                    self.control("Cancel", Action::Dismiss),
                    self.button(
                        self.body(self.tr_label(confirm)),
                        (!admin.busy && !admin.password.get().is_empty())
                            .then_some(Action::SubmitAdmin),
                        true
                    ),
                ]
                .spacing(6),
            )
            .into()
    }

    fn jobs(self) -> El<'a> {
        let mut jobs = column![].spacing(10);
        if self.app.jobs.is_empty() {
            return self.caption(self.tr_label("No file operations yet")).into();
        }
        for job in self.app.jobs.iter().rev() {
            let title = match &job.operation {
                Operation::Create {
                    directory: true, ..
                } => "Create folder",
                Operation::Create {
                    directory: false, ..
                } => "Create file",
                Operation::Rename { .. } => "Rename",
                Operation::Transfer { cut: true, .. } => "Cut",
                Operation::Transfer { cut: false, .. } => "Copy",
                Operation::Trash(_) => "Move to Trash",
                Operation::Restore(_) => "Restore",
                Operation::Purge(_) | Operation::Erase(_) => "Delete permanently",
                Operation::EmptyTrash(_) => "Empty Trash",
                Operation::Link { symbolic: true, .. } => "Create symbolic link",
                Operation::Link {
                    symbolic: false, ..
                } => "Create hard link",
                Operation::Undo(_) => "Undo",
                Operation::Tags { .. } => "Tags",
                Operation::Compress { .. } => "Compress",
                Operation::Extract(_) => "Extract here",
            };
            let (status, count) =
                job.outcome
                    .as_ref()
                    .map_or(("Working…", job.progress.items), |outcome| {
                        let label = if outcome.cancelled {
                            "Cancelled"
                        } else if !outcome.errors.is_empty() {
                            "Failed"
                        } else {
                            "Completed"
                        };
                        (label, outcome.completed)
                    });
            let header = row![
                self.body(self.tr_label(title)),
                Space::new().width(Fill),
                self.caption(format!("{} · {count}/{}", self.tr_label(status), job.total)),
            ]
            .spacing(5)
            .align_y(Alignment::Center);
            let mut info = column![header].spacing(4);
            if let Some(outcome) = &job.outcome {
                if outcome.skipped > 0 {
                    info = info.push(self.caption(format!(
                        "{} · {}",
                        self.tr_label("Skipped"),
                        outcome.skipped
                    )));
                }
                for error in &outcome.errors {
                    info = info.push(self.caption(error).color(self.design.danger));
                }
            } else {
                info = info.push(self.job_bar(job).length(Fill).girth(5));
                if job.progress.total_bytes > 0 {
                    info = info.push(self.caption(format!(
                        "{} / {}",
                        byte_size(job.progress.bytes),
                        byte_size(job.progress.total_bytes)
                    )));
                }
            }
            jobs = jobs.push(
                self.panel(info, self.design.surface, 8.)
                    .padding(9)
                    .width(Fill),
            );
        }
        if self.app.jobs.iter().any(|job| job.outcome.is_none()) {
            jobs = jobs.push(self.control("Cancel", Action::CancelJob));
        }
        jobs.into()
    }

    /// Barre d'avancement d'une opération.
    fn job_bar(self, job: &crate::browser::Job) -> widget::ProgressBar<'a> {
        let d = self.design;
        let track = mix(d.surface, d.ink, 0.15);
        widget::progress_bar(0.0..=1.0, job.ratio()).style(move |_| widget::progress_bar::Style {
            background: iced::Background::Color(track),
            bar: iced::Background::Color(d.accent),
            border: Border {
                radius: 3.0.into(),
                ..Default::default()
            },
        })
    }

    /// L'opération en cours, au pied de la fenêtre : titre, barre et part
    /// faite ; un clic ouvre la liste des opérations.
    fn job_strip(self) -> Option<El<'a>> {
        let job = self.app.jobs.iter().find(|job| {
            job.outcome.is_none() && (job.privileged || Some(job.id) == self.app.active_job)
        })?;
        let title = match &job.operation {
            Operation::Transfer { cut: true, .. } => "Moving",
            Operation::Transfer { cut: false, .. } => "Copying",
            Operation::Trash(_) => "Move to Trash",
            Operation::Erase(_) | Operation::Purge(_) | Operation::EmptyTrash(_) => {
                "Delete permanently"
            }
            Operation::Compress { .. } => "Compressing",
            Operation::Extract(_) => "Extracting",
            _ => "Working…",
        };
        let detail = if job.progress.total_bytes > 0 {
            format!(
                "{} · {} / {}",
                self.tr_label(title),
                byte_size(job.progress.bytes),
                byte_size(job.progress.total_bytes)
            )
        } else {
            format!(
                "{} · {}/{}",
                self.tr_label(title),
                job.progress.items,
                job.total
            )
        };
        let content = row![
            self.caption(detail).wrapping(text::Wrapping::None),
            self.job_bar(job).length(120).girth(5),
            self.caption(format!("{:.0} %", job.ratio() * 100.))
                .wrapping(text::Wrapping::None),
        ]
        .spacing(7)
        .align_y(Alignment::Center);
        Some(self.button(content, Some(Action::Jobs), false).into())
    }

    fn time_machine(self, timeline: &'a crate::backup::Timeline) -> El<'a> {
        use crate::backup::Work;

        let mut content = column![].spacing(9).width(Fill);
        if !timeline.versions.is_empty() {
            let mut dates = column![].spacing(3).width(Fill);
            for (index, version) in timeline.versions.iter().enumerate() {
                let label = row![
                    self.body(&version.date),
                    Space::new().width(Fill),
                    self.caption(&version.short_id),
                ]
                .align_y(Alignment::Center);
                dates = dates.push(
                    self.button(
                        label,
                        timeline
                            .busy
                            .is_none()
                            .then_some(Action::ChooseBackupDate(index)),
                        timeline.selected == Some(index),
                    )
                    .width(Fill),
                );
            }
            content = content
                .push(self.caption(self.tr_label("Choose a backup date")))
                .push(container(scrollable(dates).width(Fill)).max_height(220));
        } else if timeline.busy.is_none() && timeline.error.is_none() {
            content = content.push(self.body(self.tr_label("No backup dates for this selection")));
        }
        if let Some(work) = timeline.busy {
            let label = match work {
                Work::History => "Loading backup dates…",
                Work::Check => "Checking this backup…",
                Work::Restore => "Restoring from backup…",
            };
            content = content.push(self.caption(self.tr_label(label)));
        }
        if let Some(error) = &timeline.error {
            content = content.push(self.body(error).color(self.design.danger));
        }
        if let Some(results) = &timeline.results {
            for result in results {
                if let Some(destination) = &result.destination {
                    content = content.push(self.body(destination.display().to_string()));
                } else if let Some(error) = &result.error {
                    content = content.push(
                        self.body(format!("{} · {error}", result.source.display()))
                            .color(self.design.danger),
                    );
                }
            }
        } else if let Some(found) = &timeline.found {
            if found.is_empty() {
                content = content.push(
                    self.body(self.tr_label("The selected items are absent from this backup")),
                );
            } else {
                content = content
                    .push(self.body(format!(
                        "{} / {} · {}",
                        found.len(),
                        timeline.paths.len(),
                        self.tr_label("Selected items available")
                    )))
                    .push(self.caption(
                        self.tr_label("Dated copies will appear alongside the current items."),
                    ));
            }
        }
        if !timeline.versions.is_empty() && timeline.results.is_none() {
            content = content.push(
                self.button(
                    self.body(self.tr_label("Restore available items")),
                    timeline
                        .can_restore()
                        .then_some(Action::RestoreBackupVersion),
                    true,
                ),
            );
        }
        content.into()
    }

    fn plugins(self, browser: &'a Browser) -> El<'a> {
        let plugins = &self.app.settings.plugins;
        let mut controls = column![
            self.heading(self.tr_label("Search")),
            toggler(plugins.index)
                .label(self.tr_label("Hyprdesk index (:f)"))
                .on_toggle(move |value| self.act(Action::IndexEnabled(value)))
                .text_size(self.size()),
            self.caption(self.tr_label("Default search engine")),
            row![
                self.button(
                    self.body(self.tr_label("Direct search")),
                    Some(Action::SearchBackend(SearchBackend::Direct)),
                    plugins.search == SearchBackend::Direct || !plugins.index
                ),
                self.button(
                    self.body(self.tr_label("Hyprdesk index")),
                    plugins
                        .index
                        .then_some(Action::SearchBackend(SearchBackend::Indexed)),
                    plugins.index && plugins.search == SearchBackend::Indexed
                ),
            ]
            .spacing(5),
            self.caption(
                self.tr_label("Use :f or :local to select an engine for a single search.")
            ),
            self.rule(),
            row![
                column![
                    toggler(plugins.backup)
                        .label(self.tr_label("Backup"))
                        .on_toggle(move |enabled| self.act(Action::BackupEnabled(enabled)))
                        .text_size(self.size()),
                    self.caption(self.tr_label(if self.app.backup_available {
                        "Hyprdesk backup sources"
                    } else {
                        "Requires Hyprdesk"
                    })),
                ]
                .spacing(3)
                .width(Fill),
                self.button(
                    self.body(self.tr_label("Manage")),
                    (plugins.backup && self.app.backup_available && !self.app.backup_busy)
                        .then_some(Action::OpenBackup),
                    false,
                ),
            ]
            .align_y(Alignment::Center)
            .spacing(8),
            self.rule(),
            self.heading(self.tr_label("Network")),
        ]
        .spacing(9)
        .width(Fill);
        let busy = self.app.network_busy();
        if !plugins.connections.is_empty() {
            controls = controls.push(self.caption(self.tr_label("Saved connections")));
        }
        for profile in &plugins.connections {
            let can_open = plugins.network.contains(&profile.protocol)
                && self.app.network_ready.contains(&profile.protocol);
            controls = controls.push(
                row![
                    self.button(
                        self.filename(&profile.uri),
                        (can_open && !busy)
                            .then(|| Action::OpenSavedConnection(profile.uri.clone())),
                        false
                    )
                    .width(Fill),
                    self.button(
                        self.body(self.tr_label("Forget")),
                        (!busy).then(|| Action::ForgetConnection(profile.uri.clone())),
                        false
                    ),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
            );
        }
        for protocol in Protocol::ALL {
            let enabled = plugins.network.contains(&protocol);
            let available = self.app.network_ready.contains(&protocol);
            let state = if available {
                self.tr_label("Available").into()
            } else {
                format!("{} {}", self.tr_label("Requires"), protocol.packages())
            };
            let card = row![
                column![
                    toggler(enabled)
                        .label(protocol.title())
                        .text_size(self.size())
                        .on_toggle(
                            move |enabled| self.act(Action::NetworkEnabled(protocol, enabled))
                        ),
                    self.caption(state),
                ]
                .spacing(3)
                .width(Fill),
                self.button(
                    self.body(self.tr_label("Connect")),
                    (enabled && available && !busy).then_some(Action::Connect(protocol)),
                    false
                ),
            ]
            .spacing(9)
            .align_y(Alignment::Center);
            controls = controls.push(
                self.panel(card, self.design.surface, 8.)
                    .padding(9)
                    .width(Fill),
            );
        }
        for mount in &self.app.mounts {
            let browse = mount
                .path
                .as_ref()
                .map(|path| Action::Navigate(Route::Local(path.clone())));
            let line = row![
                self.button(self.body(mount.server.uri.as_str()), browse, false)
                    .width(Fill),
                self.button(
                    self.body(self.tr_label("Disconnect")),
                    (!busy).then(|| Action::Disconnect(mount.server.uri.clone())),
                    false
                ),
            ]
            .spacing(6)
            .align_y(Alignment::Center);
            controls = controls.push(line);
        }
        if busy {
            controls = controls.push(self.control("Cancel connection", Action::CancelConnection));
        }
        if let Some(status) = &browser.status {
            controls = controls.push(self.body(status));
        }
        controls.into()
    }

    fn backup(self, browser: &'a Browser) -> El<'a> {
        let tab = browser.tab();
        let busy = self.app.backup_busy;
        let mut content = column![
            self.caption(self.tr_label("Hyprdesk includes these items in its configured backups.")),
            self.button(
                self.body(self.tr_label("Add selected items")),
                (!busy && !matches!(tab.place(), Place::Trash) && !tab.slot().selected.is_empty())
                    .then_some(Action::AddToBackup),
                true,
            ),
        ]
        .spacing(9)
        .width(Fill);
        if busy {
            content = content.push(self.caption(self.tr_label("Loading…")));
        } else if self.app.backup_sources.is_empty() && browser.status.is_none() {
            content = content.push(self.caption(self.tr_label("No items selected for backup")));
        }
        for path in &self.app.backup_sources {
            content = content.push(
                row![
                    self.ellipsized(display_name(path), path.to_str().unwrap_or_default()),
                    self.button(
                        self.body(self.tr_label("Remove")),
                        (!busy).then(|| Action::RemoveFromBackup(path.clone())),
                        false,
                    )
                ]
                .spacing(7)
                .align_y(Alignment::Center),
            );
        }
        if let Some(status) = &browser.status {
            content = content.push(self.body(status));
        }
        content.into()
    }

    fn connection(self, browser: &'a Browser, form: &'a crate::network::NetworkForm) -> El<'a> {
        let protocol = form.protocol;
        let busy = self.app.network_busy();
        let browse = form.is_smb_root();
        let mut content = column![
            self.heading(protocol.title()),
            self.caption(self.tr_label("Server address")),
            text_input(protocol.example(), &form.address)
                .id(input_id(self.id, "server"))
                .on_input_maybe(
                    (!busy).then_some(move |value| self.act(Action::ConnectAddress(value)))
                )
                .on_submit(self.act(Action::SubmitConnection))
                .padding(8)
                .size(self.size())
                .font(self.design.typography.body),
        ]
        .spacing(8)
        .width(Fill);
        if protocol == Protocol::Smb {
            content = content.push(
                toggler(form.credentials.anonymous)
                    .label(self.tr_label("Guest"))
                    .on_toggle_maybe(
                        (!busy).then_some(move |value| self.act(Action::ConnectGuest(value))),
                    )
                    .text_size(self.size()),
            );
            if !form.credentials.anonymous {
                content = content.push(
                    text_input(self.tr_label("Domain (optional)"), &form.credentials.domain)
                        .on_input_maybe(
                            (!busy).then_some(move |value| self.act(Action::ConnectDomain(value))),
                        )
                        .padding(8)
                        .size(self.size())
                        .font(self.design.typography.body),
                );
            }
        }
        if matches!(protocol, Protocol::Smb | Protocol::WebDav) && !form.credentials.anonymous {
            content = content.push(
                text_input(
                    self.tr_label("Password (if required)"),
                    form.credentials.password.get(),
                )
                .on_input_maybe((!busy).then_some(move |password| {
                    self.act(Action::ConnectPassword(crate::backend::Password::new(
                        password,
                    )))
                }))
                .on_submit(self.act(Action::SubmitConnection))
                .padding(8)
                .size(self.size())
                .secure(true)
                .font(self.design.typography.body),
            );
        }
        if protocol == Protocol::Sshfs {
            content = content
                .push(self.caption(self.tr_label("SSHFS uses your SSH agent and known_hosts.")));
        }
        if protocol == Protocol::WebDav {
            content = content
                .push(self.caption(self.tr_label("Use davs:// for an encrypted connection.")));
        }
        content = content.push(
            toggler(form.remember)
                .label(self.tr_label("Remember this connection"))
                .on_toggle_maybe(
                    (!busy)
                        .then_some(move |remember| self.act(Action::RememberConnection(remember))),
                )
                .text_size(self.size()),
        );
        content = content.push(if busy {
            self.control("Cancel connection", Action::CancelConnection)
        } else {
            self.button(
                self.body(self.tr_label(if browse { "List shares" } else { "Connect" })),
                (!form.address.trim().is_empty()).then_some(Action::SubmitConnection),
                true,
            )
        });
        if busy {
            content = content.push(self.caption(self.tr_label(if browse {
                "Looking for shares…"
            } else {
                "Connecting…"
            })));
        }
        if let Some(shares) = &form.shares {
            if shares.is_empty() {
                content = content.push(self.caption(self.tr_label(
                    "No shares listed. If you know the share name, add it to the address.",
                )));
            } else {
                let names = column(shares.iter().map(|name| {
                    self.button(
                        self.body(display_name(std::path::Path::new(name)))
                            .width(Fill),
                        (!busy).then(|| Action::ConnectShare(name.clone())),
                        false,
                    )
                    .width(Fill)
                    .into()
                }))
                .spacing(3)
                .width(Fill);
                content = content
                    .push(self.caption(self.tr_label("Available shares")))
                    .push(container(scrollable(names)).max_height(150));
            }
        }
        if let Some(status) = &browser.status {
            content = content.push(self.body(status));
        }
        content.into()
    }

    fn tour(self, step: usize) -> El<'a> {
        let steps = crate::tour::STEPS;
        let current = &steps[step];
        let mut keys = column![].spacing(7);
        for (shortcut, action) in current.shortcuts {
            let keys_label = match shortcut {
                crate::tour::Keys::Fixed(label) => self.tr_label(label),
                crate::tour::Keys::Command(command) => match self.keys(*command) {
                    Some(label) => label,
                    None => continue,
                },
            };
            keys = keys.push(
                row![
                    self.panel(
                        self.caption(self.tr_label(keys_label))
                            .font(self.design.typography.mono),
                        self.design.background,
                        5.
                    )
                    .padding([3, 8]),
                    self.body(self.tr_label(action)),
                ]
                .spacing(10)
                .align_y(Alignment::Center),
            );
        }
        let end = step + 1 == steps.len();
        column![
            row![
                glyph(current.icon, 27., self.design.accent),
                self.heading(self.tr_label(current.title)),
                Space::new().width(Fill),
                self.caption(format!("{} / {}", step + 1, steps.len())),
            ]
            .spacing(10)
            .align_y(Alignment::Center),
            self.body(self.tr_label(current.description)),
            keys,
            self.rule(),
            row![
                self.control("Skip tour", Action::TourFinish),
                Space::new().width(Fill),
                self.button(
                    self.body(self.tr_label("Back")),
                    (step > 0).then_some(Action::TourBack),
                    false
                ),
                self.button(
                    self.body(self.tr_label(if end { "Finish" } else { "Continue" })),
                    Some(Action::TourNext),
                    true
                ),
            ]
            .spacing(5)
            .align_y(Alignment::Center),
        ]
        .spacing(14)
        .width(Fill)
        .into()
    }

    fn settings(self) -> El<'a> {
        let settings = &self.app.settings;
        let custom = settings.layout != crate::layout::Layout::default();
        let mut appearances = row![].spacing(5);
        for appearance in [Appearance::Hyprdesk, Appearance::Dark, Appearance::Light] {
            appearances = appearances.push(self.button(
                self.body(self.lang.appearance(appearance)),
                Some(Action::Appearance(appearance)),
                settings.appearance == appearance,
            ));
        }
        let mut modes = row![].spacing(5);
        for mode in Mode::ALL {
            modes = modes.push(self.button(
                self.body(self.lang.mode(mode)),
                Some(Action::DefaultMode(mode)),
                settings.default_mode == mode,
            ));
        }
        // Jeu de raccourcis (MLG-559), et ses touches principales sous les
        // boutons : le choix se voit avant d'être essayé.
        let mut keymaps = row![].spacing(5);
        for keymap in crate::keymap::Keymap::ALL {
            keymaps = keymaps.push(self.button(
                self.body(keymap.name(self.lang)),
                Some(Action::Keymap(keymap)),
                settings.keymap == keymap,
            ));
        }
        let summary = [
            ("Parent folder", Command::Parent),
            ("Back", Command::Back),
            ("Open", Command::Open),
            ("Rename", Command::Rename),
            ("Move to Trash", Command::Trash),
            ("Get Info", Command::Properties),
        ]
        .into_iter()
        .filter_map(|(label, command)| {
            let colon = if self.lang.french() { " : " } else { ": " };
            Some(format!(
                "{}{colon}{}",
                self.tr_label(label),
                self.keys(command)?
            ))
        })
        .collect::<Vec<_>>()
        .join(" · ");
        let setting = |label, range, value, action: fn(f32) -> Action| {
            column![
                row![
                    self.caption(self.tr_label(label)),
                    Space::new().width(Fill),
                    self.caption(format!("{value:.0} px"))
                ],
                slider(range, value, move |value| self.act(action(value))).step(1_f32),
            ]
            .spacing(6)
        };
        column![
            self.caption(self.tr_label("Appearance")),
            appearances,
            self.caption(self.tr_label("Default view")),
            modes.wrap(),
            self.caption(self.tr_label("Keyboard shortcuts")),
            keymaps.wrap(),
            self.caption(summary).wrapping(text::Wrapping::WordOrGlyph),
            self.rule(),
            // Recomposer la fenêtre par glisser-déposer (MLG-563).
            self.caption(self.tr_label("Window layout")),
            row![
                self.button(
                    row![
                        glyph("layout", 15., self.design.accent),
                        self.body(self.tr_label("Arrange blocks…")),
                    ]
                    .spacing(7)
                    .align_y(Alignment::Center),
                    Some(Action::Arrange(true)),
                    true
                ),
                self.button(
                    self.body(self.tr_label("Reset layout")).color(if custom {
                        self.design.ink
                    } else {
                        self.design.muted
                    }),
                    custom.then_some(Action::ArrangeReset),
                    false
                ),
            ]
            .spacing(7),
            self.rule(),
            setting(
                "Icon size",
                32. ..=128.,
                settings.icon_size,
                Action::IconSize
            ),
            setting(
                "Text size",
                12. ..=22.,
                settings.text_size,
                Action::TextSize
            ),
            setting(
                "Sidebar width",
                140. ..=420.,
                settings.sidebar_width,
                Action::SidebarWidth
            ),
            setting(
                "Inspector width",
                180. ..=440.,
                settings.inspector_width,
                Action::InspectorWidth
            ),
            self.rule(),
            self.rule(),
            row![
                self.control("Plugins", Action::Plugins),
                self.control("Guided tour", Action::Tour)
            ]
            .spacing(7),
            toggler(settings.restore_session)
                .label(self.tr_label("Restore session"))
                .on_toggle(move |value| self.act(Action::RestoreSession(value)))
                .text_size(self.size()),
            toggler(settings.preview_hex)
                .label(self.tr_label("Show unknown binary files in hexadecimal"))
                .on_toggle(move |value| self.act(Action::PreviewHex(value)))
                .text_size(self.size()),
        ]
        .spacing(12)
        .into()
    }
}

fn one_line<'a>(name: impl widget::text::IntoFragment<'a>, size: f32) -> widget::Text<'a> {
    text(name).size(size).wrapping(text::Wrapping::None)
}

fn short(value: &str, limit: usize) -> String {
    let characters = value.chars().count();
    if characters <= limit {
        return value.into();
    }
    let left = limit * 2 / 3;
    let right = limit - left - 1;
    format!(
        "{}…{}",
        value.chars().take(left).collect::<String>(),
        value.chars().skip(characters - right).collect::<String>()
    )
}

fn file_icon<'a>(kind: Kind, edge: f32) -> El<'a> {
    let data: &'static [u8] = match kind {
        Kind::Directory => include_bytes!("../../hyprdesk-files/assets/folder.svg"),
        Kind::Image => include_bytes!("../../hyprdesk-files/assets/image.svg"),
        Kind::Text => include_bytes!("../../hyprdesk-files/assets/text.svg"),
        Kind::Pdf => include_bytes!("../../hyprdesk-files/assets/pdf.svg"),
        Kind::Media => include_bytes!("../../hyprdesk-files/assets/media.svg"),
        Kind::Archive => include_bytes!("../../hyprdesk-files/assets/archive.svg"),
        Kind::Special | Kind::File => include_bytes!("../../hyprdesk-files/assets/file.svg"),
    };
    svg(svg::Handle::from_memory(data))
        .width(edge)
        .height(edge)
        .into()
}

fn glyph<'a>(name: &'static str, edge: f32, color: Color) -> El<'a> {
    let paths = match name {
        "left" => "M19 12H5m0 0 6-6m-6 6 6 6",
        "right" => "M5 12h14m0 0-6-6m6 6-6 6",
        "up" => "M12 19V5m0 0-6 6m6-6 6 6",
        "reload" => "M20 12a8 8 0 1 1-2.34-5.66M20 4v5h-5",
        "down" => "m6 9 6 6 6-6",
        "chevron" => "m9 6 6 6-6 6",
        "home" => "M3 10 12 3l9 7v10H3zm6 10v-6h6v6",
        "folder" => "M3 7h7l2 2h9v11H3z",
        "file" => "M6 3h8l4 4v14H6zm8 0v5h4M9 12h6m-6 4h6",
        "grid" => "M4 4h6v6H4zm10 0h6v6h-6zM4 14h6v6H4zm10 0h6v6h-6z",
        "list" => "M4 6h1m4 0h11M4 12h1m4 0h11M4 18h1m4 0h11",
        "columns" => "M3 4h18v16H3zm6 0v16m6-16v16",
        "gallery" => "M4 4h16v11H4zm0 15h3m3 0h4m3 0h3M7 12l3-3 3 3 2-2 2 2",
        "split" => "M3 4h18v16H3zm9 0v16M6 8h3m6 0h3",
        "sidebar" => "M3 4h18v16H3zm6 0v16M5 8h2m-2 4h2",
        "search" => "M17 10a7 7 0 1 1-14 0 7 7 0 0 1 14 0zm-2 5 5 5",
        "info" => "M21 12a9 9 0 1 1-18 0 9 9 0 0 1 18 0zM12 11v6m0-10v.1",
        "plus" => "M12 5v14M5 12h14",
        "minus" => "M5 12h14",
        "close" => "m6 6 12 12M6 18 18 6",
        "dots" => "M5 12h.1m6.9 0h.1m6.9 0h.1",
        "star" => "m12 3 3 6 7 1-5 5 1 6-6-3-6 3 1-6-5-5 7-1z",
        "disk" => "M4 6h16l1 11H3zm-1 11v3h18v-3m-5 1h2",
        "eject" => "M5 15 12 5l7 10zM5 19h14",
        "trash" => "M4 6h16m-13 0 1 15h8l1-15M9 6V3h6v3m-5 4v7m4-7v7",
        "path" => "M5 4h14v16H5zm4 4 3 3-3 3m5 0h3",
        "music" => {
            "M9 18V6l11-3v13M9 18a3 3 0 1 1-6 0 3 3 0 0 1 6 0zm11-2a3 3 0 1 1-6 0 3 3 0 0 1 6 0z"
        }
        "play" => "M4 5h16v14H4zm6 4 5 3-5 3z",
        "activity" => "M3 13h4l3-7 4 12 3-5h4",
        // Prise de glissé : six points (MLG-563).
        "grip" => "M9 6h.01M15 6h.01M9 12h.01M15 12h.01M9 18h.01M15 18h.01",
        // Disposition : une fenêtre découpée en blocs (MLG-563).
        "layout" => "M4 4h16v16H4zm0 5h16M9 9v11",
        "settings" => {
            "M12 4v3m0 10v3m8-8h-3M7 12H4m2-6 2 2m8 8 2 2m-12 0 2-2m8-8 2-2m-2 4a4 4 0 1 1-8 0 4 4 0 0 1 8 0z"
        }
        _ => "M5 12h14",
    };
    let data = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="{paths}" fill="none" stroke="#ffffff" stroke-width="1.65" stroke-linecap="round" stroke-linejoin="round"/></svg>"##
    );
    svg(svg::Handle::from_memory(data.into_bytes()))
        .width(edge)
        .height(edge)
        .style(move |_, _| svg::Style { color: Some(color) })
        .into()
}

fn tag_color(value: &str, fallback: Color) -> Color {
    value
        .strip_prefix('#')
        .filter(|hex| hex.len() == 6)
        .and_then(|hex| u32::from_str_radix(hex, 16).ok())
        .map_or(fallback, |hex| {
            Color::from_rgb8((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
        })
}
