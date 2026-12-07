//! Menu des actions et menus contextuels.

use super::*;
use iced::widget::column;

impl<'a> Ui<'a> {
    pub(super) fn actions(self, browser: &'a Browser) -> El<'a> {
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
    pub(super) fn context_menu(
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
    pub(super) fn menu_groups(self, browser: &'a Browser, menu: Menu) -> Vec<Vec<MenuItem>> {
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
    pub(super) fn sort_label(self, sort: Sort, arrow: &'static str) -> &'static str {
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
}
