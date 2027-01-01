//! Opérations sur les fichiers : dépôts, presse-papiers, corbeille, archives, reprise en administrateur.

use super::*;

impl App {
    pub(super) fn files_action(
        &mut self,
        id: window::Id,
        browser: &mut Browser,
        action: FileAction,
    ) -> Task<Message> {
        match action {
            FileAction::DropHover(path) => {
                if let Some(drag) = &mut browser.drag {
                    drag.target = Some(path);
                }
            }
            FileAction::DropLeave(path) => {
                if let Some(drag) = &mut browser.drag
                    && drag.target.as_ref() == Some(&path)
                {
                    drag.target = None;
                }
            }
            FileAction::DropOn(destination) => {
                if let Some(drag) = take_drag(browser) {
                    return self.drop_into(browser, drag.paths, destination, keys_of(browser));
                }
            }
            FileAction::DropOnPane(pane) => {
                if let Some(Place::Local(destination)) = browser
                    .panes
                    .get(pane)
                    .map(|pane| pane.tab().place().clone())
                    && let Some(drag) = take_drag(browser)
                {
                    return self.drop_into(browser, drag.paths, destination, keys_of(browser));
                }
            }
            FileAction::DropTrash => {
                if let Some(drag) = take_drag(browser) {
                    return self.enqueue(Operation::Trash(drag.paths));
                }
            }
            FileAction::AdminPassword(password) => {
                if let Some(Dialog::Admin(admin)) = &mut browser.dialog
                    && !admin.busy
                {
                    admin.password = password;
                }
            }
            FileAction::SubmitAdmin => {
                let Some(Dialog::Admin(admin)) = &mut browser.dialog else {
                    return Task::none();
                };
                if admin.busy || admin.password.get().is_empty() {
                    return Task::none();
                }
                admin.busy = true;
                admin.error = None;
                let operation = admin.retry.operation.clone();
                let password = std::mem::take(&mut admin.password);
                let job = Job::new(self.id(), operation.operation(), true);
                let (id_job, cancel) = (job.id, job.cancel.clone());
                self.jobs.push_back(job);
                return Task::stream(crate::admin::run(operation, password, cancel))
                    .map(move |event| Message::Admin(id, id_job, event));
            }
            FileAction::Copy(cut) => {
                browser.dialog = None;
                let paths = selected_paths(browser);
                if !paths.is_empty() {
                    // Presse-papiers système (bureau, Nautilus, Dolphin…),
                    // et une copie interne au cas où il serait injoignable.
                    self.clip.internal = Some(Clipboard {
                        paths: paths.clone(),
                        cut,
                    });
                    self.clip.files = Some(true);
                    return Task::perform(
                        async move {
                            tokio::task::spawn_blocking(move || {
                                hyprdesk_dnd::clipboard::write(&paths, cut)
                                    .map_err(|e| e.to_string())
                            })
                            .await
                            .map_err(|e| e.to_string())
                            .and_then(|r| r)
                        },
                        // Une erreur ne se montre pas : la copie interne sert.
                        |result| {
                            if let Err(e) = result {
                                eprintln!("kinesis-scout: clipboard: {e}");
                            }
                            Message::Noop
                        },
                    );
                }
            }
            FileAction::Paste => {
                if local_destination(browser).is_none() {
                    return self.unavailable_destination(browser);
                }
                return Task::perform(
                    async {
                        tokio::task::spawn_blocking(hyprdesk_dnd::clipboard::read)
                            .await
                            .map_err(|e| e.to_string())
                            .and_then(|r| r.map_err(|e| e.to_string()))
                    },
                    move |result| Message::Pasted(id, result),
                );
            }
            FileAction::Duplicate => {
                browser.dialog = None;
                let Some(destination) = local_destination(browser) else {
                    return self.unavailable_destination(browser);
                };
                return self.enqueue(Operation::Transfer {
                    sources: selected_paths(browser),
                    destination,
                    cut: false,
                    collision: Collision::KeepBoth,
                });
            }
            FileAction::OtherPane(cut) => {
                if browser.panes.len() == 2 {
                    let Place::Local(destination) = browser.panes[1 - browser.active].tab().place()
                    else {
                        return self.unavailable_destination(browser);
                    };
                    browser.dialog = Some(Dialog::Transfer {
                        sources: selected_paths(browser),
                        destination: destination.clone(),
                        cut,
                    });
                }
            }
            FileAction::CopyPath => {
                browser.dialog = None;
                let path = browser
                    .tab()
                    .slot()
                    .current()
                    .map(|entry| {
                        entry
                            .trash
                            .as_ref()
                            .map_or_else(|| entry.path.clone(), |item| item.original_path())
                    })
                    .or_else(|| browser.tab().place().root().map(Path::to_path_buf));
                if let Some(path) = path {
                    return iced::clipboard::write(path.to_string_lossy().into_owned());
                }
            }
            FileAction::Link(symbolic) => {
                browser.dialog = None;
                let Some(entry) = browser
                    .tab()
                    .slot()
                    .current()
                    .filter(|entry| entry.trash.is_none())
                else {
                    return Task::none();
                };
                let Some(destination) = local_destination(browser) else {
                    return self.unavailable_destination(browser);
                };
                let mut name = entry.name.clone();
                name.push(".link");
                return self.enqueue(Operation::Link {
                    source: entry.path.clone(),
                    destination: destination.join(name),
                    symbolic,
                });
            }
            FileAction::OpenWith(app_id) => {
                let (paths, mimes, always) = match browser.dialog.take() {
                    Some(Dialog::OpenWith {
                        paths,
                        mimes,
                        always,
                        ..
                    }) => (paths, mimes, always),
                    _ => (selected_paths(browser), Vec::new(), false),
                };
                let Some(app) = self.apps.get(&app_id).cloned() else {
                    return Task::none();
                };
                if paths.is_empty() {
                    return Task::none();
                }
                let launch = self.launch_app(id, &app, &paths);
                if always && !mimes.is_empty() {
                    let save = Task::perform(
                        async move {
                            tokio::task::spawn_blocking(move || {
                                crate::apps::set_default(&mimes, &app_id).map_err(|e| e.to_string())
                            })
                            .await
                            .map_err(|e| e.to_string())?
                        },
                        move |result| Message::Feedback(Some(id), result),
                    )
                    .chain(self.load_apps());
                    return Task::batch([launch, save]);
                }
                return launch;
            }
            FileAction::OpenWithDialog => {
                let paths = selected_paths(browser);
                if paths.is_empty() {
                    return Task::none();
                }
                let mimes = selection_mimes(browser);
                browser.dialog = Some(Dialog::OpenWith {
                    paths,
                    mimes,
                    filter: String::new(),
                    always: false,
                });
                return Task::batch([focus_input(input_id(id, "open-with")), self.load_apps()]);
            }
            FileAction::OpenWithFilter(value) => {
                if let Some(Dialog::OpenWith { filter, .. }) = &mut browser.dialog {
                    *filter = value;
                }
            }
            FileAction::OpenWithAlways(value) => {
                if let Some(Dialog::OpenWith { always, .. }) = &mut browser.dialog {
                    *always = value;
                }
            }
            FileAction::ArchiveFormat(format) => {
                if let Some(Dialog::Text {
                    command: TextCommand::Compress,
                    value,
                }) = &mut browser.dialog
                {
                    *value = crate::archive::with_format(value, format);
                }
                return focus_input(input_id(id, "form"));
            }
            // Chiffrer : .zip ou .7z seulement ; un autre format passe à .zip.
            FileAction::ArchiveEncrypt(encrypt) => {
                browser.secret.encrypt = encrypt;
                browser.status = None;
                if encrypt
                    && let Some(Dialog::Text {
                        command: TextCommand::Compress,
                        value,
                    }) = &mut browser.dialog
                    && !crate::archive::format_of(value).is_some_and(crate::archive::encryptable)
                {
                    *value = crate::archive::with_format(value, ".zip");
                }
                if encrypt {
                    return focus_input(input_id(id, "archive-password"));
                }
            }
            FileAction::ArchivePassword(password) => {
                browser.secret.password = password;
                browser.status = None;
            }
            FileAction::ArchiveConfirm(password) => {
                browser.secret.confirm = password;
                browser.status = None;
            }
            FileAction::UnlockPassword(value) => {
                if let Some(Dialog::Unlock { password, .. }) = &mut browser.dialog {
                    *password = value;
                }
            }
            FileAction::SubmitUnlock => {
                let Some(Dialog::Unlock {
                    archives, password, ..
                }) = browser.dialog.take()
                else {
                    return Task::none();
                };
                if password.get().is_empty() {
                    browser.dialog = Some(Dialog::Unlock {
                        archives,
                        password,
                        wrong: false,
                    });
                    return Task::none();
                }
                return self.enqueue(Operation::Extract {
                    archives,
                    password: Some(password),
                });
            }
            FileAction::Extract => {
                if !self.settings.plugins.archive {
                    return Task::none();
                }
                browser.dialog = None;
                let archives: Vec<PathBuf> = selected_paths(browser)
                    .into_iter()
                    .filter(|path| crate::archive::is_archive(path) && !path.is_dir())
                    .collect();
                if local_destination(browser).is_none() {
                    return self.unavailable_destination(browser);
                }
                return self.enqueue(Operation::Extract {
                    archives,
                    password: None,
                });
            }
            FileAction::Terminal => {
                browser.dialog = None;
                let directory = browser
                    .tab()
                    .slot()
                    .current()
                    .filter(|entry| entry.is_dir() && entry.trash.is_none())
                    .map(|entry| entry.path.clone())
                    .unwrap_or_else(|| browser.primary_path(&self.roots.home));
                if !self.settings.plugins.terminal {
                    return Task::none();
                }
                let (program, args) =
                    crate::terminal::command(&self.terminal_line(), Some(&directory), &[]);
                return external(id, program, args, Some(directory));
            }
            FileAction::Trash => {
                browser.dialog = None;
                return self.enqueue(Operation::Trash(selected_paths(browser)));
            }
            FileAction::Restore => {
                browser.dialog = None;
                return self.enqueue(Operation::Restore(selected_trash(browser)));
            }
            FileAction::Purge => {
                let items = selected_trash(browser);
                if !items.is_empty() {
                    browser.dialog = Some(Dialog::Purge(items));
                }
            }
            FileAction::EmptyTrash => {
                if self.emptying_trash() {
                    return Task::none();
                }
                let request = self.id();
                browser.status = None;
                browser.dialog = Some(Dialog::EmptyTrash {
                    request,
                    items: None,
                });
                return Task::perform(
                    async {
                        tokio::task::spawn_blocking(operations::trash_snapshot)
                            .await
                            .map_err(|error| error.to_string())?
                    },
                    move |result| Message::TrashSnapshot(id, request, result),
                );
            }
            FileAction::Erase => {
                let paths = selected_paths(browser);
                if !paths.is_empty() {
                    browser.dialog = Some(Dialog::Erase(paths));
                }
            }
            FileAction::ConfirmPurge => match browser.dialog.take() {
                Some(Dialog::Purge(items)) => return self.enqueue(Operation::Purge(items)),
                Some(Dialog::EmptyTrash {
                    items: Some(items), ..
                }) if !self.emptying_trash() => {
                    return self.enqueue(Operation::EmptyTrash(items));
                }
                Some(Dialog::Erase(paths)) => return self.enqueue(Operation::Erase(paths)),
                _ => {}
            },
            FileAction::Transfer(collision) => {
                if let Some(Dialog::Transfer {
                    sources,
                    destination,
                    cut,
                }) = browser.dialog.take()
                {
                    // Fichiers coupés collés : le presse-papiers est vidé.
                    if cut && self.clip.pending_cut.take().is_some_and(|p| p == sources) {
                        self.clip.internal = None;
                        self.clip.files = Some(false);
                        std::thread::spawn(hyprdesk_files::clipboard::cut_pasted);
                    }
                    return self.enqueue(Operation::Transfer {
                        sources,
                        destination,
                        cut,
                        collision,
                    });
                }
            }
            FileAction::Undo => {
                browser.dialog = None;
                if let Some(steps) = self.undo.pop() {
                    return self.enqueue(Operation::History { steps, redo: false });
                }
                browser.status = Some(self.lang.get("Nothing to undo").into());
            }
            FileAction::Redo => {
                browser.dialog = None;
                if let Some(steps) = self.redo.pop() {
                    return self.enqueue(Operation::History { steps, redo: true });
                }
                browser.status = Some(self.lang.get("Nothing to redo").into());
            }
            FileAction::PauseJob(job, on) => {
                if let Some(job) = self.running_job(job)
                    && (job.pausable() || !on)
                {
                    job.pause(on);
                }
            }
            FileAction::StopJob(id) => {
                if let Some(job) = self.running_job(id) {
                    job.cancel.store(true, Ordering::Relaxed);
                } else if let Some(job) = self
                    .jobs
                    .iter_mut()
                    .find(|job| job.id == id && job.outcome.is_none())
                {
                    // Encore dans la file : rien n'a commencé.
                    job.outcome = Some(operations::Outcome {
                        cancelled: true,
                        ..Default::default()
                    });
                }
            }
        }
        Task::none()
    }
}
