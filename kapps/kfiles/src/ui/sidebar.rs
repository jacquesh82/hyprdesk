//! Barre latérale : emplacements, volumes, réseau.

use super::*;
use crate::browser::{DiskAction, VolumeMenu};
use iced::widget::column;

impl<'a> Ui<'a> {
    pub(super) fn sidebar(self, browser: &'a Browser) -> El<'a> {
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
                        groups = groups.push(self.location(
                            self.tr_label("Recent").into(),
                            "recent",
                            Route::Recent,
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
                                Some(Action::Shell(ShellAction::RemoveFavorite(path))),
                            ));
                        }
                        groups =
                            groups.push(self.control(
                                "Add to favorites",
                                Action::Shell(ShellAction::AddFavorite),
                            ));
                    }
                }
                4 => {
                    let plugins = &self.app.settings.plugins;
                    if !plugins.connections.is_empty()
                        || !plugins.network.is_empty()
                        || !self.app.net.mounts.is_empty()
                    {
                        groups = groups.push(self.group("Network", 4, browser.sidebar_sections[4]));
                        if browser.sidebar_sections[4] {
                            for profile in &plugins.connections {
                                let path = self
                                    .app
                                    .net
                                    .mounts
                                    .iter()
                                    .find(|mount| mount.server.uri == profile.uri)
                                    .and_then(|mount| mount.path.as_deref());
                                groups = groups.push(self.network_location(
                                    profile.display_label(),
                                    &profile.uri,
                                    (!self.app.network_busy()).then(|| {
                                        Action::Net(NetAction::OpenSavedConnection(
                                            profile.uri.clone(),
                                        ))
                                    }),
                                    path,
                                    tab,
                                ));
                            }
                            for mount in &self.app.net.mounts {
                                if let Some(path) = &mount.path
                                    && !plugins
                                        .connections
                                        .iter()
                                        .any(|profile| profile.uri == mount.server.uri)
                                {
                                    groups = groups.push(self.network_location(
                                        mount.server.display_label(),
                                        &mount.server.uri,
                                        Some(Action::Nav(NavAction::Navigate(Route::Local(
                                            path.clone(),
                                        )))),
                                        Some(path),
                                        tab,
                                    ));
                                }
                            }
                            groups = groups.push(self.control(
                                "Manage connections",
                                Action::Service(ServiceAction::Plugins),
                            ));
                        }
                    }
                }
                5 => {
                    if self.app.storage.disks.iter().any(|volume| volume.removable) {
                        groups = groups.push(self.group(
                            "Removable devices",
                            5,
                            browser.sidebar_sections[5],
                        ));
                        if browser.sidebar_sections[5] {
                            for volume in self
                                .app
                                .storage
                                .disks
                                .iter()
                                .filter(|volume| volume.removable)
                            {
                                groups = groups.push(self.volume(volume, tab));
                            }
                        }
                    }
                }
                1 => {
                    groups = groups.push(self.group("Locations", 1, browser.sidebar_sections[1]));
                    if browser.sidebar_sections[1] {
                        groups = groups
                            .push(self.mount(
                                self.tr_label("File system").into(),
                                Path::new("/"),
                                tab,
                            ))
                            .push(self.location(
                                self.tr_label("Trash").into(),
                                "trash",
                                Route::Trash,
                                tab,
                                None,
                            ));
                        for volume in self
                            .app
                            .storage
                            .disks
                            .iter()
                            .filter(|volume| !volume.removable)
                        {
                            groups = groups.push(self.volume(volume, tab));
                        }
                        for path in &self.app.storage.mounts {
                            if self
                                .app
                                .storage
                                .disks
                                .iter()
                                .any(|volume| volume.mount_points.contains(path))
                            {
                                continue;
                            }
                            groups = groups.push(self.mount(display_name(path), path, tab));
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
                                    Some(Action::Nav(NavAction::RemoveSearch(index))),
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
                                    Some(Action::Nav(NavAction::Navigate(route))),
                                    active,
                                )
                                .width(Fill);
                            groups = groups.push(mouse_area(item).on_right_press(
                                self.act(Action::Tag(TagAction::RenameTag(tag.id.clone()))),
                            ));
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
                    Some(Action::Panel(PanelAction::Jobs)),
                    "Operations",
                    self.app.jobs.iter().any(|job| job.outcome.is_none())
                ),
                self.control("Operations", Action::Panel(PanelAction::Jobs)),
                Space::new().width(Fill),
                self.glyph(
                    "settings",
                    Some(Action::Panel(PanelAction::Settings)),
                    "Settings",
                    false
                ),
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

    pub(super) fn group(self, title: &'static str, index: usize, open: bool) -> El<'a> {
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
            Some(Action::Shell(ShellAction::Section(index))),
            false,
        )
        .width(Fill)
        .into()
    }

    pub(super) fn network_location(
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

    pub(super) fn volume(self, volume: &'a crate::udisks::Volume, tab: &Tab) -> El<'a> {
        let busy = self.app.storage.jobs.contains(&volume.id);
        let mounted = !volume.mount_points.is_empty();
        let active = tab.place().root().is_some_and(|path| {
            volume
                .mount_points
                .iter()
                .any(|mount| path.starts_with(mount))
        });
        let open = (!busy).then(|| Action::Nav(NavAction::OpenVolume(volume.id.clone())));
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
                (!busy).then(|| Action::Nav(NavAction::UnmountVolume(volume.id.clone()))),
                "Unmount",
                false,
            )
        } else {
            self.button(self.caption(self.tr_label("Mount")), open, false)
                .into()
        };
        self.with_volume_menu(
            row![item, action]
                .spacing(3)
                .align_y(Alignment::Center)
                .into(),
            VolumeMenu::volume(volume),
        )
    }

    /// Un point de montage qu’UDisks2 ne gère pas : le système, un partage.
    fn mount(self, label: String, path: &Path, tab: &Tab) -> El<'a> {
        let target = VolumeMenu::mount(label.clone(), path.to_path_buf());
        self.with_volume_menu(
            self.location(label, "disk", Route::Local(path.to_path_buf()), tab, None),
            target,
        )
    }

    /// Clic droit : capacité, montage, formatage et partitions (MLG-787).
    fn with_volume_menu(self, item: El<'a>, target: VolumeMenu) -> El<'a> {
        mouse_area(item)
            .on_right_press(self.act(Action::Disk(DiskAction::Menu(target))))
            .into()
    }

    pub(super) fn location_icon(self, glyph_name: &'static str) -> El<'a> {
        let name = match glyph_name {
            "home" => "user-home",
            "folder" => "folder",
            "trash" => "user-trash",
            "recent" => "document-open-recent",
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

    pub(super) fn location(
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
                Action::File(FileAction::DropOn(path.clone())),
                Some(path.clone()),
                drag.target.as_ref() == Some(path),
            )),
            Route::Trash => Some((Action::File(FileAction::DropTrash), None, false)),
            _ => None,
        });
        let main = self
            .button(
                row![self.location_icon(icon), one_line(label, self.size())]
                    .spacing(9)
                    .align_y(Alignment::Center),
                Some(Action::Nav(NavAction::Navigate(route))),
                active || drop.as_ref().is_some_and(|(_, _, hovered)| *hovered),
            )
            .width(Fill);
        // Pendant un glissé, un emplacement reçoit ce qu'on y dépose.
        let main: El<'a> = match drop {
            Some((action, path, _)) => {
                let mut area = mouse_area(main).on_release(self.act(action));
                if let Some(path) = path {
                    area = area
                        .on_enter(self.act(Action::File(FileAction::DropHover(path.clone()))))
                        .on_exit(self.act(Action::File(FileAction::DropLeave(path))));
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
                    if matches!(remove, Action::Nav(NavAction::RemoveSearch(_))) {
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
}
