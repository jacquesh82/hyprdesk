//! Sauvegardes, extensions, connexions réseau et visite guidée.

use super::*;
use iced::widget::column;

/// L'exemple du champ de commande du plugin Terminal : une commande, pas un
/// texte à traduire.
const TERMINAL_EXAMPLE: &str = "hyprterm --hold";

impl<'a> Ui<'a> {
    pub(super) fn time_machine(self, timeline: &'a crate::backup::Timeline) -> El<'a> {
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
                            .then_some(Action::Service(ServiceAction::ChooseBackupDate(index))),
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
                        .then_some(Action::Service(ServiceAction::RestoreBackupVersion)),
                    true,
                ),
            );
        }
        content.into()
    }

    /// Plugin Terminal (MLG-593) : allumé ou non, et quel terminal.
    fn terminal_plugin(self) -> El<'a> {
        use crate::terminal::{self as term, Choice, ChoiceKind};
        let app = self.app;
        let enabled = app.settings.plugins.terminal;
        let desktop = app
            .desktop
            .preferences
            .as_ref()
            .map_or(&[] as &[String], |d| d.terminal.as_slice());
        let automatic = term::resolve(&[], desktop, app.hyprterm);
        let mut choices = vec![Choice {
            kind: ChoiceKind::Desktop,
            label: format!(
                "{} ({})",
                self.tr_label("Like the desktop"),
                term::label(&automatic)
            ),
        }];
        choices.extend(term::installed().into_iter().map(|known| Choice {
            kind: ChoiceKind::Known(known.program),
            label: known.name.into(),
        }));
        choices.push(Choice {
            kind: ChoiceKind::Custom,
            label: self.tr_label("Other command…").into(),
        });
        let kind = term::current(&app.settings.terminal, app.terminal_custom);
        let selected = choices
            .iter()
            .find(|c| c.kind == kind)
            .cloned()
            .or_else(|| {
                // Un terminal choisi mais absent du poste : sa commande.
                Some(Choice {
                    kind: ChoiceKind::Custom,
                    label: self.tr_label("Other command…").into(),
                })
            });
        let mut column = column![
            toggler(enabled)
                .label(self.tr_label("Terminal"))
                .on_toggle(move |on| self.act(Action::Service(ServiceAction::TerminalEnabled(on))))
                .text_size(self.size()),
            self.caption(self.tr_label(
                "“Open in terminal” on a folder and on the background; terminal apps open there too"
            )),
        ]
        .spacing(3);
        if enabled {
            column = column.push(
                row![
                    self.body(self.tr_label("Terminal to use")).width(Fill),
                    iced::widget::pick_list(choices, selected, move |choice: Choice| {
                        self.act(Action::Service(ServiceAction::TerminalChoice(choice.kind)))
                    })
                    .text_size(self.size()),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
            );
            if kind == ChoiceKind::Custom {
                column = column
                    .push(
                        iced::widget::text_input(
                            TERMINAL_EXAMPLE,
                            &app
                                .terminal_draft
                                .clone()
                                .unwrap_or_else(|| app.settings.terminal.join(" ")),
                        )
                        .on_input(move |text| {
                            self.act(Action::Service(ServiceAction::TerminalCommand(text)))
                        })
                        .size(self.size())
                        .font(self.design.typography.mono),
                    )
                    .push(self.caption(self.tr_label(
                        "The folder and the command are added in the way of known terminals; otherwise -e"
                    )));
            }
        }
        column.into()
    }

    pub(super) fn plugins(self, browser: &'a Browser) -> El<'a> {
        let plugins = &self.app.settings.plugins;
        let mut controls = column![
            self.heading(self.tr_label("Search")),
            toggler(plugins.index)
                .label(self.tr_label("Hyprdesk index (:f)"))
                .on_toggle(
                    move |value| self.act(Action::Service(ServiceAction::IndexEnabled(value)))
                )
                .text_size(self.size()),
            self.caption(self.tr_label("Default search engine")),
            row![
                self.button(
                    self.body(self.tr_label("Direct search")),
                    Some(Action::Service(ServiceAction::SearchBackend(
                        SearchBackend::Direct
                    ))),
                    plugins.search == SearchBackend::Direct || !plugins.index
                ),
                self.button(
                    self.body(self.tr_label("Hyprdesk index")),
                    plugins
                        .index
                        .then_some(Action::Service(ServiceAction::SearchBackend(
                            SearchBackend::Indexed
                        ))),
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
                        .on_toggle(move |enabled| self
                            .act(Action::Service(ServiceAction::BackupEnabled(enabled))))
                        .text_size(self.size()),
                    self.caption(self.tr_label(if self.app.backup.available {
                        "Hyprdesk backup sources"
                    } else {
                        "Requires Hyprdesk"
                    })),
                ]
                .spacing(3)
                .width(Fill),
                self.button(
                    self.body(self.tr_label("Manage")),
                    (plugins.backup && self.app.backup.available && !self.app.backup.busy)
                        .then_some(Action::Service(ServiceAction::OpenBackup)),
                    false,
                ),
            ]
            .align_y(Alignment::Center)
            .spacing(8),
            self.rule(),
            column![
                toggler(plugins.archive)
                    .label(self.tr_label("Compression"))
                    .on_toggle(move |enabled| self
                        .act(Action::Service(ServiceAction::ArchiveEnabled(enabled))))
                    .text_size(self.size()),
                self.caption(self.tr_label(if crate::archive::seven_zip().is_some() {
                    "zip, 7z, tar.gz, tar.xz, tar.zst, tar.bz2; encryption with 7-Zip"
                } else {
                    "zip, tar.gz, tar.xz, tar.zst, tar.bz2; install 7-Zip (7zip) for 7z and encryption"
                })),
            ]
            .spacing(3),
            self.rule(),
            column![
                toggler(plugins.checksum)
                    .label(self.tr_label("Checksums"))
                    .on_toggle(move |enabled| self
                        .act(Action::Service(ServiceAction::ChecksumEnabled(enabled))))
                    .text_size(self.size()),
                self.caption(self.tr_label("MD5, SHA-1, SHA-256 and SHA-512 in Get Info")),
            ]
            .spacing(3),
            self.rule(),
            self.terminal_plugin(),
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
                && self.app.net.ready.contains(&profile.protocol);
            controls = controls.push(
                row![
                    self.button(
                        self.filename(&profile.uri),
                        (can_open && !busy).then(|| Action::Net(NetAction::OpenSavedConnection(
                            profile.uri.clone()
                        ))),
                        false
                    )
                    .width(Fill),
                    self.button(
                        self.body(self.tr_label("Forget")),
                        (!busy)
                            .then(|| Action::Net(NetAction::ForgetConnection(profile.uri.clone()))),
                        false
                    ),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
            );
        }
        for protocol in Protocol::ALL {
            let enabled = plugins.network.contains(&protocol);
            let available = self.app.net.ready.contains(&protocol);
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
                        .on_toggle(move |enabled| self
                            .act(Action::Net(NetAction::NetworkEnabled(protocol, enabled)))),
                    self.caption(state),
                ]
                .spacing(3)
                .width(Fill),
                self.button(
                    self.body(self.tr_label("Connect")),
                    (enabled && available && !busy)
                        .then_some(Action::Net(NetAction::Connect(protocol))),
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
        for mount in &self.app.net.mounts {
            let browse = mount
                .path
                .as_ref()
                .map(|path| Action::Nav(NavAction::Navigate(Route::Local(path.clone()))));
            let line = row![
                self.button(self.body(mount.server.uri.as_str()), browse, false)
                    .width(Fill),
                self.button(
                    self.body(self.tr_label("Disconnect")),
                    (!busy).then(|| Action::Net(NetAction::Disconnect(mount.server.uri.clone()))),
                    false
                ),
            ]
            .spacing(6)
            .align_y(Alignment::Center);
            controls = controls.push(line);
        }
        if busy {
            controls = controls.push(self.control(
                "Cancel connection",
                Action::Net(NetAction::CancelConnection),
            ));
        }
        if let Some(status) = &browser.status {
            controls = controls.push(self.body(status));
        }
        controls.into()
    }

    pub(super) fn backup(self, browser: &'a Browser) -> El<'a> {
        let tab = browser.tab();
        let busy = self.app.backup.busy;
        let mut content = column![
            self.caption(self.tr_label("Hyprdesk includes these items in its configured backups.")),
            self.button(
                self.body(self.tr_label("Add selected items")),
                (!busy && !matches!(tab.place(), Place::Trash) && !tab.slot().selected.is_empty())
                    .then_some(Action::Service(ServiceAction::AddToBackup)),
                true,
            ),
        ]
        .spacing(9)
        .width(Fill);
        if busy {
            content = content.push(self.caption(self.tr_label("Loading…")));
        } else if self.app.backup.sources.is_empty() && browser.status.is_none() {
            content = content.push(self.caption(self.tr_label("No items selected for backup")));
        }
        for path in &self.app.backup.sources {
            content = content.push(
                row![
                    self.ellipsized(display_name(path), path.to_str().unwrap_or_default()),
                    self.button(
                        self.body(self.tr_label("Remove")),
                        (!busy).then(|| Action::Service(ServiceAction::RemoveFromBackup(
                            path.clone()
                        ))),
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

    pub(super) fn connection(
        self,
        browser: &'a Browser,
        form: &'a crate::network::NetworkForm,
    ) -> El<'a> {
        let protocol = form.protocol;
        let busy = self.app.network_busy();
        let browse = form.is_smb_root();
        let mut content = column![
            self.heading(protocol.title()),
            self.caption(self.tr_label("Server address")),
            text_input(protocol.example(), &form.address)
                .id(input_id(self.id, "server"))
                .on_input_maybe((!busy).then_some(move |value| {
                    self.act(Action::Net(NetAction::ConnectAddress(value)))
                }))
                .on_submit(self.act(Action::Net(NetAction::SubmitConnection)))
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
                    .on_toggle_maybe((!busy).then_some(move |value| {
                        self.act(Action::Net(NetAction::ConnectGuest(value)))
                    }))
                    .text_size(self.size()),
            );
            if !form.credentials.anonymous {
                content = content.push(
                    text_input(self.tr_label("Domain (optional)"), &form.credentials.domain)
                        .on_input_maybe((!busy).then_some(move |value| {
                            self.act(Action::Net(NetAction::ConnectDomain(value)))
                        }))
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
                    self.act(Action::Net(NetAction::ConnectPassword(
                        crate::backend::Password::new(password),
                    )))
                }))
                .on_submit(self.act(Action::Net(NetAction::SubmitConnection)))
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
                .on_toggle_maybe((!busy).then_some(move |remember| {
                    self.act(Action::Net(NetAction::RememberConnection(remember)))
                }))
                .text_size(self.size()),
        );
        content = content.push(if busy {
            self.control(
                "Cancel connection",
                Action::Net(NetAction::CancelConnection),
            )
        } else {
            self.button(
                self.body(self.tr_label(if browse { "List shares" } else { "Connect" })),
                (!form.address.trim().is_empty())
                    .then_some(Action::Net(NetAction::SubmitConnection)),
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
                        (!busy).then(|| Action::Net(NetAction::ConnectShare(name.clone()))),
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

    pub(super) fn tour(self, step: usize) -> El<'a> {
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
                self.control("Skip tour", Action::Panel(PanelAction::TourFinish)),
                Space::new().width(Fill),
                self.button(
                    self.body(self.tr_label("Back")),
                    (step > 0).then_some(Action::Panel(PanelAction::TourBack)),
                    false
                ),
                self.button(
                    self.body(self.tr_label(if end { "Finish" } else { "Continue" })),
                    Some(Action::Panel(PanelAction::TourNext)),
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
}
