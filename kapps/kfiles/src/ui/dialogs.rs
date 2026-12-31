//! Dialogues, reprise en administrateur et opérations en cours.

use super::*;
use iced::widget::column;

impl<'a> Ui<'a> {
    pub(super) fn dialog(self, browser: &'a Browser, dialog: &'a Dialog) -> El<'a> {
        let tab = browser.tab();
        let mut content = column![].spacing(9).width(Fill);
        let title = match dialog {
            // Rendu par `context_menu`, au-dessus de la fenêtre.
            Dialog::Context { .. } => return Space::new().into(),
            Dialog::Admin(admin) => {
                content = content.push(self.admin(admin));
                "Administrator rights"
            }
            Dialog::Unlock {
                archives,
                password,
                wrong,
            } => {
                content = content.push(self.unlock(archives, password, *wrong));
                "Encrypted archive"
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
            Dialog::Disk(panel) => {
                let id = self.id;
                content = content.push(
                    panel
                        .vue(self.partitions())
                        .map(move |m| Message::Disk(id, m)),
                );
                "Partitions and formatting"
            }
            Dialog::Tour(step) => {
                content = content.push(self.tour(*step));
                "Guided tour"
            }

            Dialog::Palette(value) => {
                content = content.push(
                    text_input(self.tr_label("Search actions"), value)
                        .id(input_id(self.id, "palette"))
                        .on_input(move |value| {
                            self.act(Action::Panel(PanelAction::PaletteInput(value)))
                        })
                        .on_submit(self.act(Action::Panel(PanelAction::PaletteSubmit)))
                        .padding(8)
                        .size(self.size()),
                );
                for (label, action) in palette_actions(self.lang, &self.app.settings.plugins, value)
                    .into_iter()
                    .take(9)
                {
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
                        valid_name(value)
                            && crate::archive::format_of(value).is_some()
                            && browser.secret.problem().is_none()
                    }
                    _ => valid_name(value),
                };
                content = content.push(
                    text_input(self.tr_label("Name"), value)
                        .id(input_id(self.id, "form"))
                        .on_input(move |value| {
                            self.act(Action::Panel(PanelAction::FormInput(value)))
                        })
                        .on_submit(self.act(Action::Panel(PanelAction::SubmitForm)))
                        .padding(8)
                        .size(self.size()),
                );
                if matches!(command, TextCommand::Compress) {
                    // Le format suit l'extension ; les boutons la changent.
                    // Chiffrée, seuls .zip et .7z restent proposés.
                    let secret = &browser.secret;
                    let current = crate::archive::format_of(value);
                    let mut formats = row![].spacing(4);
                    for format in crate::archive::writable() {
                        let allowed = !secret.encrypt || crate::archive::encryptable(format);
                        formats = formats.push(self.button(
                            self.body(format).color(if allowed {
                                self.design.ink
                            } else {
                                self.design.muted
                            }),
                            allowed.then_some(Action::File(FileAction::ArchiveFormat(format))),
                            current == Some(format),
                        ));
                    }
                    content = content.push(formats.wrap().vertical_spacing(4));
                    content = content.push(self.archive_secret(secret));
                }
                content = content.push(
                    row![
                        Space::new().width(Fill),
                        self.control("Cancel", Action::Panel(PanelAction::Dismiss)),
                        self.button(
                            self.body(self.tr_label(if matches!(command, TextCommand::Compress) {
                                "Compress"
                            } else {
                                "Save"
                            })),
                            valid.then_some(Action::Panel(PanelAction::SubmitForm)),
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
                        .on_input(move |value| {
                            self.act(Action::File(FileAction::OpenWithFilter(value)))
                        })
                        .padding(8)
                        .size(self.size()),
                );
                // Sous la recherche, avant les listes : en bas, la case
                // passait hors de vue derrière une centaine d'applications
                // (MLG-581). Le type dit ce qu'elle change.
                if !mimes.is_empty() {
                    content = content.push(
                        column![
                            toggler(*always)
                                .label(self.tr_label("Always use for this file type"))
                                .on_toggle(move |value| {
                                    self.act(Action::File(FileAction::OpenWithAlways(value)))
                                })
                                .text_size(self.size()),
                            self.caption(mimes.join(", ")),
                        ]
                        .spacing(2),
                    );
                }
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
                    let name = self.menu_label(
                        Cow::Owned(app.name.clone()),
                        if default { Tone::Default } else { Tone::Plain },
                    );
                    let mut label = row![name.size(self.size()), Space::new().width(Fill)]
                        .spacing(8)
                        .align_y(Alignment::Center);
                    if default {
                        label = label.push(self.caption(self.tr_label("Default")));
                    }
                    self.button(
                        label,
                        Some(Action::File(FileAction::OpenWith(app.id.clone()))),
                        false,
                    )
                    .width(Fill)
                };
                if !recommended.is_empty() {
                    content = content.push(self.caption(self.tr_label("Recommended applications")));
                    let default = self.app.apps.default_for(mimes);
                    for app in &recommended {
                        content = content.push(line(app, default.is_some_and(|d| d.id == app.id)));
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
                            self.control(
                                "Stop on conflict",
                                Action::File(FileAction::Transfer(Collision::Stop))
                            ),
                            self.control(
                                "Skip conflicts",
                                Action::File(FileAction::Transfer(Collision::Skip))
                            ),
                            self.button(
                                self.body(self.tr_label("Keep both")),
                                Some(Action::File(FileAction::Transfer(Collision::KeepBoth))),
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
                            self.control("Cancel", Action::Panel(PanelAction::Dismiss)),
                            self.button(
                                self.body(self.tr_label(action)).color(self.design.danger),
                                Some(Action::File(FileAction::ConfirmPurge)),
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
                                .then(|| Action::Tag(TagAction::ToggleTag(tag.id.clone())));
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
                                    self.control(
                                        "Rename",
                                        Action::Tag(TagAction::RenameTag(tag.id.clone()))
                                    ),
                                    self.glyph(
                                        "close",
                                        Some(Action::Tag(TagAction::RemoveTag(tag.id.clone()))),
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
                                .on_input(
                                    move |value| self.act(Action::Tag(TagAction::TagInput(value)))
                                )
                                .on_submit(self.act(Action::Tag(TagAction::SaveTag)))
                                .padding(8)
                                .size(self.size()),
                            self.control(
                                if rename.is_some() {
                                    "Save"
                                } else {
                                    "Create tag"
                                },
                                Action::Tag(TagAction::SaveTag)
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
                content = content.push(self.info_page(browser));
                "Get Info"
            }
        };
        let heading = row![
            self.heading(self.tr_label(title)),
            Space::new().width(Fill),
            self.glyph(
                "close",
                (!matches!(dialog, Dialog::TimeMachine(timeline) if timeline.busy == Some(crate::backup::Work::Restore))
                    && !matches!(dialog, Dialog::Disk(panel) if panel.occupe()))
                    .then_some(Action::Panel(PanelAction::Dismiss)),
                "Close",
                false,
            ),
        ]
        .align_y(Alignment::Center);
        // Informations (MLG-732) : les onglets restent en haut, et la fenêtre
        // garde sa hauteur d'un onglet à l'autre pour qu'ils ne bougent pas.
        let properties = matches!(dialog, Dialog::Properties);
        let mut body = column![heading, self.rule()].spacing(12);
        if properties && let Some(tabs) = self.info_tabs(browser) {
            body = body.push(tabs);
        }
        let mut content = scrollable(content.padding(2)).width(Fill);
        if matches!(dialog, Dialog::Disk(_)) {
            // La barre de défilement à côté du disque, pas dessus.
            content = content.spacing(6);
        }
        let body = body.push(content);
        let height = (browser.size.height - 45.).clamp(330., 600.);
        let panel = self
            .panel(body, self.design.raised, 15.)
            .padding(16)
            .width(Fill)
            // Un disque se dessine en largeur.
            .max_width(if matches!(dialog, Dialog::Disk(_)) {
                780
            } else {
                500
            })
            .max_height(height);
        if properties {
            panel.height(height.min(540.)).into()
        } else {
            panel.into()
        }
    }

    /// Mot de passe pour reprendre en administrateur une opération refusée.
    /// Chiffrement d'une archive à créer (MLG-586) : la case, puis le mot de
    /// passe et sa confirmation. Sans 7-Zip, la case est grisée et dit
    /// pourquoi.
    fn archive_secret(self, secret: &'a crate::browser::Secret) -> El<'a> {
        let seven = crate::archive::seven_zip().is_some();
        let mut toggle = toggler(secret.encrypt)
            .label(self.tr_label("Encrypt with a password"))
            .text_size(self.size());
        if seven {
            toggle = toggle
                .on_toggle(move |value| self.act(Action::File(FileAction::ArchiveEncrypt(value))));
        }
        let mut c = column![toggle].spacing(6);
        if !seven {
            return c
                .push(self.caption(self.tr_label("Requires 7-Zip (7zip package)")))
                .into();
        }
        if !secret.encrypt {
            return c.into();
        }
        let field = |label: &'static str, id: &'static str, value: &'a str, confirm: bool| {
            text_input(self.tr_label(label), value)
                .id(input_id(self.id, id))
                .on_input(move |value| {
                    let password = crate::backend::Password::new(value);
                    self.act(Action::File(if confirm {
                        FileAction::ArchiveConfirm(password)
                    } else {
                        FileAction::ArchivePassword(password)
                    }))
                })
                .on_submit(self.act(Action::Panel(PanelAction::SubmitForm)))
                .secure(true)
                .padding(8)
                .size(self.size())
                .font(self.design.typography.body)
        };
        c = c
            .push(field(
                "Password",
                "archive-password",
                secret.password.get(),
                false,
            ))
            .push(field(
                "Confirm password",
                "archive-confirm",
                secret.confirm.get(),
                true,
            ))
            .push(self.caption(self.tr_label("AES-256. With .7z, file names are encrypted too.")));
        if !secret.confirm.get().is_empty()
            && let Some(problem) = secret.problem()
        {
            c = c.push(
                self.caption(self.tr_label(problem))
                    .color(self.design.danger),
            );
        }
        c.into()
    }

    /// Mot de passe d'archives chiffrées à extraire (MLG-586).
    fn unlock(
        self,
        archives: &'a [PathBuf],
        password: &'a crate::backend::Password,
        wrong: bool,
    ) -> El<'a> {
        let mut c = column![self.body(self.tr_label("This archive is protected by a password."))]
            .spacing(9)
            .width(Fill);
        for archive in archives.iter().take(4) {
            c = c.push(self.caption(display_name(archive)));
        }
        if archives.len() > 4 {
            c = c.push(self.caption(format!("+{}", archives.len() - 4)));
        }
        c = c.push(
            text_input(self.tr_label("Password"), password.get())
                .id(input_id(self.id, "unlock"))
                .on_input(move |value| {
                    self.act(Action::File(FileAction::UnlockPassword(
                        crate::backend::Password::new(value),
                    )))
                })
                .on_submit(self.act(Action::File(FileAction::SubmitUnlock)))
                .secure(true)
                .padding(8)
                .size(self.size())
                .font(self.design.typography.body),
        );
        if wrong {
            c = c.push(
                self.body(self.tr_label("Wrong password. Try again."))
                    .color(self.design.danger),
            );
        }
        c.push(
            row![
                Space::new().width(Fill),
                self.control("Cancel", Action::Panel(PanelAction::Dismiss)),
                self.button(
                    self.body(self.tr_label("Extract")),
                    (!password.get().is_empty()).then_some(Action::File(FileAction::SubmitUnlock)),
                    true
                ),
            ]
            .spacing(6),
        )
        .into()
    }

    pub(super) fn admin(self, admin: &'a Admin) -> El<'a> {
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
                    self.act(Action::File(FileAction::AdminPassword(
                        crate::backend::Password::new(password),
                    )))
                }))
                .on_submit(self.act(Action::File(FileAction::SubmitAdmin)))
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
                    self.control("Cancel", Action::Panel(PanelAction::Dismiss)),
                    self.button(
                        self.body(self.tr_label(confirm)),
                        (!admin.busy && !admin.password.get().is_empty())
                            .then_some(Action::File(FileAction::SubmitAdmin)),
                        true
                    ),
                ]
                .spacing(6),
            )
            .into()
    }

    pub(super) fn jobs(self) -> El<'a> {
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
                Operation::History { redo: false, .. } => "Undo",
                Operation::History { redo: true, .. } => "Redo",
                Operation::Tags { .. } => "Tags",
                Operation::Compress { .. } => "Compress",
                Operation::Extract { .. } => "Extract here",
                Operation::ExtractPart { .. } => "Extract",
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
            jobs = jobs.push(self.control("Cancel", Action::File(FileAction::CancelJob)));
        }
        jobs.into()
    }

    /// Barre d'avancement d'une opération.
    pub(super) fn job_bar(self, job: &crate::browser::Job) -> widget::ProgressBar<'a> {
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
    pub(super) fn job_strip(self) -> Option<El<'a>> {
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
            Operation::Extract { .. } | Operation::ExtractPart { .. } => "Extracting",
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
        Some(
            self.button(content, Some(Action::Panel(PanelAction::Jobs)), false)
                .into(),
        )
    }
}
