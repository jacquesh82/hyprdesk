//! Menu des actions et menus contextuels.

use super::*;
use crate::browser::DiskAction;
use hyprdesk_partitions::panneau::{Cible, Formulaire, jauge};
use hyprdesk_preview::dirstats::short_size;
use iced::widget::column;

impl<'a> Ui<'a> {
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
        let mut head = 0.;
        if menu == Menu::Volume
            && let Some(target) = &browser.volume_menu
        {
            let (header, height) = self.volume_header(target);
            list = list
                .push(header)
                .push(container(self.rule()).padding([4, 6]));
            head = height;
            rules += 1;
        }
        for (index, group) in groups.into_iter().enumerate() {
            if index > 0 {
                list = list.push(container(self.rule()).padding([4, 6]));
                rules += 1;
            }
            for (label, hint, action, tone) in group {
                rows += 1;
                let label: Cow<'static, str> = match label {
                    Cow::Borrowed(label) => Cow::Borrowed(self.tr_label(label)),
                    owned => owned,
                };
                let mut line = row![
                    self.menu_label(label, tone)
                        .size(size)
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
        const WIDTH: f32 = 300.;
        const MARGIN: f32 = 6.;
        let window = browser.size;
        let height = rows as f32 * (size * 1.35 + 11.) + rules as f32 * 9. + 12. + head;
        // Le menu ⋯ (MLG-583) descend toujours sous son bouton et défile,
        // sans couvrir la barre d'outils.
        let below = matches!(menu, Menu::Actions | Menu::View);
        let room = if below {
            window.height - at.y - MARGIN
        } else {
            window.height - 2. * MARGIN
        }
        .max(80.);
        let height = height.min(room);
        let x = at.x.min(window.width - WIDTH - MARGIN).max(MARGIN);
        let y = if !below && at.y + height > window.height - MARGIN {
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
            .on_press(self.act(Action::Panel(PanelAction::Dismiss)))
            .on_right_press(self.act(Action::Panel(PanelAction::Dismiss)));
        stack![base, opaque(dismiss), placed].into()
    }

    /// En tête du menu d'un volume : son nom et sa capacité, puis la hauteur
    /// que cela prend.
    fn volume_header(self, target: &'a crate::browser::VolumeMenu) -> (El<'a>, f32) {
        let mut lines = column![
            self.body(target.label.as_str())
                .font(self.design.typography.title)
                .wrapping(text::Wrapping::None)
        ]
        .spacing(5);
        let mut height = self.size() * 1.35 + 12.;
        let line = self.design.typography.caption_size * 1.35 + 5.;
        if let Some(space) = target.space.filter(|space| space.total > 0) {
            let free = short_size(space.libre);
            let total = short_size(space.total);
            let used = short_size(space.occupe);
            lines = lines
                .push(jauge(self.partitions(), space.part()))
                .push(self.caption(if self.lang.french() {
                    format!("{free} libres sur {total}")
                } else {
                    format!("{free} free of {total}")
                }))
                .push(self.caption(if self.lang.french() {
                    format!("{used} occupés · {:.0} %", space.part() * 100.)
                } else {
                    format!("{used} used · {:.0}%", space.part() * 100.)
                }));
            height += 10. + 2. * line;
        } else if target.size > 0 {
            lines = lines.push(self.caption(short_size(target.size)));
            height += line;
        }
        let place = [
            target.kind.clone(),
            target
                .device
                .as_ref()
                .or(target.path.as_ref())
                .map(|path| path.display().to_string())
                .unwrap_or_default(),
        ]
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" · ");
        lines = lines.push(self.caption(place).wrapping(text::Wrapping::None));
        height += line;
        (container(lines).padding([6, 10]).width(Fill).into(), height)
    }

    fn volume_groups(self, browser: &'a Browser) -> Vec<Vec<MenuItem>> {
        let Some(target) = &browser.volume_menu else {
            return Vec::new();
        };
        let item = |label: &'static str, action| (Cow::Borrowed(label), None, action, Tone::Plain);
        let mut open = Vec::new();
        let busy = target
            .id
            .as_ref()
            .is_some_and(|id| self.app.storage.jobs.contains(id));
        match (&target.path, &target.id) {
            (Some(path), _) => {
                open.push(item(
                    "Open",
                    Action::Nav(NavAction::Navigate(Route::Local(path.clone()))),
                ));
                if crate::apps::which("hyprdisk") {
                    open.push(item(
                        "See what takes up space",
                        Action::Disk(DiskAction::Analyze(path.clone())),
                    ));
                }
                if let Some(id) = target.id.as_ref().filter(|_| !busy) {
                    open.push(item(
                        "Unmount",
                        Action::Nav(NavAction::UnmountVolume(id.clone())),
                    ));
                }
            }
            (None, Some(id)) if !busy => {
                open.push(item(
                    "Mount",
                    Action::Nav(NavAction::OpenVolume(id.clone())),
                ));
            }
            _ => {}
        }
        let mut disk = Vec::new();
        let panel = match (&target.device, &target.path) {
            (Some(device), _) => Some(Cible::Appareil(device.clone())),
            (None, Some(path)) if path == Path::new("/") => Some(Cible::Montage(path.clone())),
            // Un partage réseau n'a pas de partitions.
            _ => None,
        };
        if let Some(panel) = panel {
            disk.push(item(
                "Manage partitions…",
                Action::Disk(DiskAction::Panel(panel.clone(), None)),
            ));
            // Le système en cours ne se formate pas.
            if target.device.is_some() {
                disk.push((
                    Cow::Borrowed("Format…"),
                    None,
                    Action::Disk(DiskAction::Panel(panel, Some(Formulaire::Formater))),
                    Tone::Danger,
                ));
            }
        }
        vec![open, disk]
    }

    /// Entrées du menu contextuel, par groupes séparés d'un trait.
    pub(super) fn menu_groups(self, browser: &'a Browser, menu: Menu) -> Vec<Vec<MenuItem>> {
        let tab = browser.tab();
        let slot = tab.slot();
        let place = tab.place();
        let trash = matches!(place, Place::Trash);
        let local = matches!(place, Place::Local(_));
        let paste = local && self.app.can_paste();
        let item =
            |label: &'static str, hint, action| (Cow::Borrowed(label), hint, action, Tone::Plain);
        match menu {
            Menu::Volume => self.volume_groups(browser),
            // Une coche par colonne montrée ; le nom est toujours là.
            Menu::Columns => {
                let columns = &self.app.settings.list_columns;
                let choices = columns
                    .0
                    .iter()
                    // Dans un seul dossier, l'emplacement n'a rien à dire.
                    .filter(|entry| {
                        entry.column != crate::columns::Column::Location || place.scattered()
                    })
                    .map(|entry| {
                        (
                            Cow::Borrowed(entry.column.label()),
                            entry.visible.then_some("✓"),
                            Action::Tab(TabAction::ToggleColumn(entry.column)),
                            Tone::Plain,
                        )
                    })
                    .collect();
                let mut reset = Vec::new();
                if !columns.is_default() {
                    reset.push(item(
                        "Reset columns",
                        None,
                        Action::Tab(TabAction::ResetColumns),
                    ));
                }
                vec![choices, reset]
            }
            // Le bouton « Trier et filtrer » : l'ordre, puis le type montré
            // (une coche sur le choix en cours).
            Menu::View => {
                let check = |on: bool| on.then_some("✓");
                let sorting = Sort::choices(tab.place())
                    .map(|sort| {
                        let hint = (tab.sort == sort).then_some(if tab.descending {
                            "↓"
                        } else {
                            "↑"
                        });
                        item(
                            self.lang.sort(sort),
                            hint,
                            Action::Tab(TabAction::Sort(sort)),
                        )
                    })
                    .collect();
                let mut kinds = vec![item(
                    "All types",
                    check(tab.filter.is_none()),
                    Action::Tab(TabAction::Filter(None)),
                )];
                kinds.extend(Kind::FILTERS.into_iter().map(|kind| {
                    item(
                        self.lang.kind_filter(kind),
                        check(tab.filter == Some(kind)),
                        Action::Tab(TabAction::Filter(Some(kind))),
                    )
                }));
                // Une vue retenue pour ce dossier se voit, et s'oublie, ici.
                let mut kept = Vec::new();
                if self.app.view_kept(tab) {
                    kept.push(item(
                        "Reset this folder’s view",
                        None,
                        Action::Tab(TabAction::ForgetView),
                    ));
                }
                vec![sorting, kinds, kept]
            }
            // Le bouton ⋯ (MLG-583) : ce que propose le clic droit sur la
            // sélection et sur le dossier, puis la fenêtre, la vue et
            // l'application.
            Menu::Actions => {
                let mut groups = Vec::new();
                if !slot.selected.is_empty() {
                    groups.extend(self.menu_groups(browser, Menu::Items));
                }
                groups.extend(self.menu_groups(browser, Menu::Folder));
                let pane = browser.pane();
                let mut window = vec![
                    item(
                        "New window",
                        self.keys(Command::NewWindow),
                        Action::Tab(TabAction::NewWindow),
                    ),
                    item(
                        "New tab",
                        self.keys(Command::NewTab),
                        Action::Tab(TabAction::NewTab),
                    ),
                    item("Duplicate tab", None, Action::Tab(TabAction::DuplicateTab)),
                ];
                if !pane.closed.is_empty() {
                    window.push(item(
                        "Reopen closed tab",
                        self.keys(Command::ReopenTab),
                        Action::Tab(TabAction::ReopenTab),
                    ));
                }
                if pane.tabs.len() > 1 {
                    window.push(item("Detach tab", None, Action::Tab(TabAction::DetachTab)));
                }
                window.push(item(
                    "Split view",
                    self.keys(Command::Split),
                    Action::Tab(TabAction::Split),
                ));
                let settings = &self.app.settings;
                let view = vec![
                    item(
                        if settings.sidebar {
                            "Hide sidebar"
                        } else {
                            "Show sidebar"
                        },
                        self.keys(Command::Sidebar),
                        Action::Shell(ShellAction::Sidebar),
                    ),
                    item(
                        if settings.inspector {
                            "Hide inspector"
                        } else {
                            "Show inspector"
                        },
                        self.keys(Command::Inspector),
                        Action::Shell(ShellAction::Inspector),
                    ),
                    item("List columns…", None, Action::Tab(TabAction::ColumnsMenu)),
                    item(
                        "Zoom in",
                        self.keys(Command::ZoomIn),
                        Action::Tab(TabAction::Zoom(None, Zoom::Step(1))),
                    ),
                    item(
                        "Zoom out",
                        self.keys(Command::ZoomOut),
                        Action::Tab(TabAction::Zoom(None, Zoom::Step(-1))),
                    ),
                    item(
                        "Reset zoom",
                        self.keys(Command::ZoomReset),
                        Action::Tab(TabAction::Zoom(None, Zoom::Reset)),
                    ),
                ];
                let app = vec![
                    item("Operations", None, Action::Panel(PanelAction::Jobs)),
                    item("Tags", None, Action::Tag(TagAction::Tags)),
                    item(
                        "Command palette",
                        self.keys(Command::Palette),
                        Action::Panel(PanelAction::Palette),
                    ),
                    item("Plugins", None, Action::Service(ServiceAction::Plugins)),
                    item("Settings", None, Action::Panel(PanelAction::Settings)),
                    item(
                        "Guided tour",
                        self.keys(Command::Tour),
                        Action::Panel(PanelAction::Tour),
                    ),
                ];
                // Annuler, rétablir : visibles dès qu'il y a de quoi (MLG-602).
                let mut history = Vec::new();
                if !self.app.undo.is_empty() {
                    history.push(item(
                        "Undo",
                        self.keys(Command::Undo),
                        Action::File(FileAction::Undo),
                    ));
                }
                if !self.app.redo.is_empty() {
                    history.push(item(
                        "Redo",
                        self.keys(Command::Redo),
                        Action::File(FileAction::Redo),
                    ));
                }
                if !history.is_empty() {
                    groups.push(history);
                }
                groups.extend([window, view, app]);
                groups
            }
            Menu::Tab(index) => {
                let pane = browser.pane();
                let mut tabs = vec![
                    item(
                        "New tab",
                        self.keys(Command::NewTab),
                        Action::Tab(TabAction::NewTab),
                    ),
                    item("Duplicate tab", None, Action::Tab(TabAction::DuplicateTab)),
                ];
                if pane.tabs.len() > 1 {
                    tabs.push(item("Detach tab", None, Action::Tab(TabAction::DetachTab)));
                }
                if !pane.closed.is_empty() {
                    tabs.push(item(
                        "Reopen closed tab",
                        self.keys(Command::ReopenTab),
                        Action::Tab(TabAction::ReopenTab),
                    ));
                }
                vec![
                    tabs,
                    vec![
                        item(
                            "New window",
                            self.keys(Command::NewWindow),
                            Action::Tab(TabAction::NewWindow),
                        ),
                        item(
                            "Split view",
                            self.keys(Command::Split),
                            Action::Tab(TabAction::Split),
                        ),
                    ],
                    vec![item(
                        "Close tab",
                        self.keys(Command::CloseTab),
                        Action::Tab(TabAction::CloseTab(index)),
                    )],
                ]
            }
            Menu::Items if !slot.selected.is_empty() && trash => vec![
                vec![
                    item(
                        "Quick Look",
                        self.keys(Command::QuickLook),
                        Action::Peek(PeekAction::QuickLook),
                    ),
                    item(
                        "Get Info",
                        self.keys(Command::Properties),
                        Action::Panel(PanelAction::Properties),
                    ),
                ],
                vec![
                    item("Restore", None, Action::File(FileAction::Restore)),
                    (
                        "Delete permanently".into(),
                        self.keys(Command::Erase),
                        Action::File(FileAction::Purge),
                        Tone::Danger,
                    ),
                ],
            ],
            Menu::Items if !slot.selected.is_empty() => {
                let single = slot.selected.len() == 1;
                let folder = slot.current().is_some_and(|entry| entry.is_dir());
                let mut open = vec![item(
                    "Open",
                    self.keys(Command::Open),
                    Action::Pick(PickAction::OpenSelected),
                )];
                if folder {
                    open.push(item(
                        "Open in new tab",
                        None,
                        Action::Pick(PickAction::OpenSelectedTab),
                    ));
                    open.push(item(
                        "Open in new window",
                        None,
                        Action::Pick(PickAction::OpenSelectedWindow),
                    ));
                    // Plugin Terminal (MLG-593) : un dossier local.
                    if single && !trash && self.app.settings.plugins.terminal {
                        open.push(item(
                            "Open in terminal",
                            None,
                            Action::File(FileAction::Terminal),
                        ));
                    }
                }
                // Applications qui ouvrent tous les types choisis (MLG-564) :
                // celle par défaut d'abord, en gras, puis trois au plus (deux
                // pour un dossier). HyprFiles, qui l'affiche déjà, n'y est pas.
                let mimes = crate::app::selection_mimes(browser);
                // Un dossier s'ouvre ici, et une archive aussi avec le plugin
                // Compression : rien en gras.
                let here = slot.entries.iter().any(|entry| {
                    slot.selected.contains(&entry.path)
                        && (entry.is_dir()
                            || self.app.settings.plugins.archive
                                && crate::archive::is_archive(&entry.path))
                });
                let default = self.app.apps.default_for(&mimes).filter(|_| !here);
                for app in self
                    .app
                    .apps
                    .for_mimes(&mimes)
                    .into_iter()
                    .filter(|app| app.id != crate::desktop::APP_ID)
                    .take(if folder { 2 } else { 4 })
                {
                    open.push((
                        Cow::Owned(format!("{} {}", self.tr_label("Open with"), app.name)),
                        None,
                        Action::File(FileAction::OpenWith(app.id.clone())),
                        if default.is_some_and(|d| d.id == app.id) {
                            Tone::Default
                        } else {
                            Tone::Plain
                        },
                    ));
                }
                if !trash {
                    open.push(item(
                        "Open with…",
                        None,
                        Action::File(FileAction::OpenWithDialog),
                    ));
                }
                open.push(item(
                    "Quick Look",
                    self.keys(Command::QuickLook),
                    Action::Peek(PeekAction::QuickLook),
                ));
                let mut edit = vec![
                    item(
                        "Cut",
                        self.keys(Command::Cut),
                        Action::File(FileAction::Copy(true)),
                    ),
                    item(
                        "Copy",
                        self.keys(Command::Copy),
                        Action::File(FileAction::Copy(false)),
                    ),
                ];
                if paste {
                    edit.push(item(
                        "Paste",
                        self.keys(Command::Paste),
                        Action::File(FileAction::Paste),
                    ));
                }
                if local {
                    edit.push(item(
                        "Duplicate",
                        self.keys(Command::Duplicate),
                        Action::File(FileAction::Duplicate),
                    ));
                }
                if single {
                    edit.push(item(
                        "Rename",
                        self.keys(Command::Rename),
                        Action::Panel(PanelAction::Form(TextCommand::Rename)),
                    ));
                }
                if browser.panes.len() == 2 {
                    edit.push(item(
                        "Copy to other pane",
                        None,
                        Action::File(FileAction::OtherPane(false)),
                    ));
                    edit.push(item(
                        "Move to other pane",
                        None,
                        Action::File(FileAction::OtherPane(true)),
                    ));
                }
                let mut more = vec![
                    item("Tags", None, Action::Tag(TagAction::Tags)),
                    item("Copy path", None, Action::File(FileAction::CopyPath)),
                ];
                if single && local {
                    more.push(item(
                        "Create symbolic link",
                        None,
                        Action::File(FileAction::Link(true)),
                    ));
                    more.push(item(
                        "Create hard link",
                        None,
                        Action::File(FileAction::Link(false)),
                    ));
                }
                let mut archive = Vec::new();
                if local && self.app.settings.plugins.archive {
                    archive.push(item(
                        "Compress…",
                        None,
                        Action::Panel(PanelAction::Form(TextCommand::Compress)),
                    ));
                    let archives = slot.entries.iter().any(|entry| {
                        slot.selected.contains(&entry.path)
                            && !entry.is_dir()
                            && crate::archive::is_archive(&entry.path)
                    });
                    if archives {
                        archive.push(item(
                            "Extract here",
                            None,
                            Action::File(FileAction::Extract),
                        ));
                    }
                }
                let mut backup = Vec::new();
                if self.app.settings.plugins.backup && self.app.backup.available {
                    backup.push(item(
                        "Time Machine (Backup)",
                        None,
                        Action::Service(ServiceAction::TimeMachine),
                    ));
                    backup.push(item(
                        "Add to Hyprdesk backup",
                        None,
                        Action::Service(ServiceAction::AddToBackup),
                    ));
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
                        Action::File(FileAction::Trash),
                        Tone::Danger,
                    )],
                    vec![item(
                        "Get Info",
                        self.keys(Command::Properties),
                        Action::Panel(PanelAction::Properties),
                    )],
                ]
            }
            Menu::Items | Menu::Folder => {
                let mut create = Vec::new();
                if local {
                    create.push(item(
                        "Create folder",
                        self.keys(Command::NewFolder),
                        Action::Panel(PanelAction::Form(TextCommand::Folder)),
                    ));
                    create.push(item(
                        "Create file",
                        None,
                        Action::Panel(PanelAction::Form(TextCommand::File)),
                    ));
                }
                let mut edit = Vec::new();
                if paste {
                    edit.push(item(
                        "Paste",
                        self.keys(Command::Paste),
                        Action::File(FileAction::Paste),
                    ));
                }
                if !self.app.undo.is_empty() {
                    edit.push(item(
                        "Undo",
                        self.keys(Command::Undo),
                        Action::File(FileAction::Undo),
                    ));
                }
                if !self.app.redo.is_empty() {
                    edit.push(item(
                        "Redo",
                        self.keys(Command::Redo),
                        Action::File(FileAction::Redo),
                    ));
                }
                edit.push(item(
                    "Select all",
                    self.keys(Command::SelectAll),
                    Action::Pick(PickAction::SelectAll),
                ));
                let mut place_items = Vec::new();
                if local {
                    if self.app.settings.plugins.terminal {
                        place_items.push(item(
                            "Open in terminal",
                            None,
                            Action::File(FileAction::Terminal),
                        ));
                    }
                    place_items.push(item(
                        "Add to favorites",
                        self.keys(Command::Favorite),
                        Action::Shell(ShellAction::AddFavorite),
                    ));
                }
                if trash && !self.app.emptying_trash() {
                    place_items.push((
                        "Empty Trash".into(),
                        self.keys(Command::EmptyTrash),
                        Action::File(FileAction::EmptyTrash),
                        Tone::Danger,
                    ));
                }
                if matches!(place, Place::Search { .. }) {
                    place_items.push(item(
                        "Save search",
                        None,
                        Action::Nav(NavAction::SaveSearch),
                    ));
                    if let Some(root) = place.root() {
                        place_items.push(item(
                            "Clear search",
                            None,
                            Action::Nav(NavAction::Navigate(Route::Local(root.to_owned()))),
                        ));
                    }
                }
                let sorting = Sort::choices(tab.place())
                    .map(|sort| {
                        let label = match (tab.sort == sort, tab.descending) {
                            (true, true) => self.sort_label(sort, "↓"),
                            (true, false) => self.sort_label(sort, "↑"),
                            _ => self.lang.sort(sort),
                        };
                        item(label, None, Action::Tab(TabAction::Sort(sort)))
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
                            Action::Nav(NavAction::Hidden),
                        ),
                        item(
                            "Refresh",
                            self.keys(Command::Reload),
                            Action::Nav(NavAction::Reload),
                        ),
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
