//! Fenêtre Informations en onglets (MLG-732) : Général, Contenu, Droits,
//! Compression, Sauvegarde. Les gestes du clic droit n'y sont plus : chaque
//! onglet propose ce qui se règle sur l'élément.

use super::*;
use crate::{
    browser::InfoAction,
    info::{self, Page},
};
use iced::widget::{checkbox, column};

impl<'a> Ui<'a> {
    /// Les onglets, au-dessus de la page et hors de son défilement ;
    /// `None` quand il n'y a que Général.
    pub(super) fn info_tabs(self, browser: &'a Browser) -> Option<El<'a>> {
        let pages = crate::app::info_pages(browser);
        let current = crate::app::info_page(browser);
        if pages.len() < 2 {
            return None;
        }
        let mut strip = row![].spacing(4);
        for page in pages {
            strip = strip.push(self.button(
                self.body(self.tr_label(page.label())),
                Some(info_act(InfoAction::Page(page))),
                page == current,
            ));
        }
        Some(strip.wrap().vertical_spacing(4).into())
    }

    /// La page de l'onglet choisi.
    pub(super) fn info_page(self, browser: &'a Browser) -> El<'a> {
        match crate::app::info_page(browser) {
            Page::General if browser.tab().slot().selected.len() > 1 => {
                self.info_selection(browser)
            }
            Page::General => self.inspector(browser, true),
            Page::Contents => self.info_contents(browser),
            Page::Permissions => self.info_permissions(browser),
            Page::Compression => self.info_compression(browser),
            Page::Backup => self.info_backup(browser),
        }
    }

    fn info_field(self, label: &'static str, value: impl Into<El<'a>>) -> El<'a> {
        column![self.caption(self.tr_label(label)), value.into()]
            .spacing(3)
            .into()
    }

    /// Le compte rendu du dernier geste, ou « En cours… ».
    fn info_message(self, state: &'a info::Info) -> Option<El<'a>> {
        if state.busy {
            return Some(self.caption(self.tr_label("Working…")).into());
        }
        let d = self.design;
        state.message.as_ref().map(|message| match message {
            Ok(text) => self.body(text.as_str()).color(d.success).into(),
            Err(text) => self.body(text.as_str()).color(d.danger).into(),
        })
    }

    /// Général d'une sélection de plusieurs éléments : combien, leur poids
    /// et ce qu'ils contiennent.
    fn info_selection(self, browser: &'a Browser) -> El<'a> {
        let slot = browser.tab().slot();
        let mut c = column![
            self.heading(format!(
                "{} {}",
                slot.selected.len(),
                self.lang.selected(slot.selected.len())
            )),
            self.rule(),
        ]
        .spacing(11)
        .width(Fill);
        match &browser.info.summary {
            Some(o) => {
                let least = if o.complete() {
                    String::new()
                } else {
                    format!("{} ", self.tr_label("at least"))
                };
                c = c
                    .push(
                        self.info_field("Size", self.body(format!("{least}{}", byte_size(o.size)))),
                    )
                    .push(self.info_field(
                        "Contents",
                        self.body(contents_line(self.lang, o.files, o.dirs)),
                    ));
            }
            None => c = c.push(self.caption(self.tr_label("Counting the selection…"))),
        }
        c.into()
    }

    /// Contenu : taille et nombre d'éléments par type, d'un dossier ou de
    /// toute la sélection.
    fn info_contents(self, browser: &'a Browser) -> El<'a> {
        let tab = browser.tab();
        if tab.slot().selected.len() > 1 {
            return match &browser.info.summary {
                Some(o) => self.usage(o, true).into(),
                None => self
                    .caption(self.tr_label("Counting the selection…"))
                    .into(),
            };
        }
        self.occupancy(tab).unwrap_or_else(|| {
            self.caption(self.tr_label("Computing folder usage…"))
                .into()
        })
    }

    /// Droits : propriétaire et groupe, puis lecture, écriture et exécution
    /// à cocher pour chacun ; « Appliquer » les pose.
    fn info_permissions(self, browser: &'a Browser) -> El<'a> {
        let state = &browser.info;
        let slot = browser.tab().slot();
        let selected: Vec<&Entry> = slot
            .entries
            .iter()
            .filter(|entry| slot.selected.contains(&entry.path))
            .collect();
        if selected.is_empty() {
            return self.caption(self.tr_label("No selection")).into();
        }
        let me = info::me();
        let editable = !state.busy && selected.iter().all(|entry| me == 0 || entry.uid == me);
        let mut c = column![
            row![
                container(self.info_field("Owner", self.body(state.owner.as_str()))).width(Fill),
                container(self.info_field("Group", self.body(state.group.as_str()))).width(Fill),
            ]
            .spacing(12),
            self.rule(),
        ]
        .spacing(11)
        .width(Fill);
        const LABEL: f32 = 110.;
        const CELL: f32 = 80.;
        let mut grid = column![
            row![
                Space::new().width(LABEL),
                self.caption(self.tr_label("Read")).width(CELL),
                self.caption(self.tr_label("Write")).width(CELL),
                self.caption(self.tr_label("Execute")).width(CELL),
            ]
            .align_y(Alignment::Center)
        ]
        .spacing(8);
        for (label, shift) in [("Owner", 6), ("Group", 3), ("Others", 0)] {
            let mut line =
                row![self.body(self.tr_label(label)).width(LABEL)].align_y(Alignment::Center);
            for bit in [4u32, 2, 1] {
                let bit = bit << shift;
                line =
                    line.push(
                        container(
                            checkbox(state.mode & bit != 0)
                                .on_toggle_maybe(editable.then_some(move |_| {
                                    self.act(info_act(InfoAction::Toggle(bit)))
                                }))
                                .size(16),
                        )
                        .width(CELL),
                    );
            }
            grid = grid.push(line);
        }
        c = c.push(grid);
        let mut mode = format!("{} · {:04o}", info::symbolic(state.mode), state.mode);
        if state.mode != state.original {
            mode = format!(
                "{mode}   ({} {} · {:04o})",
                self.tr_label("was"),
                info::symbolic(state.original),
                state.original
            );
        }
        c = c.push(
            text(mode)
                .size(self.size() - 1.)
                .font(self.design.typography.mono),
        );
        if selected.iter().any(|entry| entry.is_dir() && !entry.link) {
            c = c
                .push(
                    checkbox(state.recursive)
                        .label(self.tr_label("Apply to enclosed items"))
                        .on_toggle_maybe(editable.then_some(move |on| {
                            self.act(info_act(InfoAction::Recursive(on)))
                        }))
                        .text_size(self.size())
                        .size(16),
                )
                .push(self.caption(self.tr_label(
                    "Folders get these rights; files get read and write, and keep their execute bit. For a folder, execute means entering it.",
                )));
        }
        if selected.len() > 1 {
            c = c.push(self.caption(format!(
                "{} {}",
                self.tr_label("Applies to the selected items:"),
                selected.len()
            )));
            if state.mixed {
                c = c.push(self.caption(self.tr_label(
                    "The items have different rights: those of the first one are shown.",
                )));
            }
        }
        if !selected.iter().all(|entry| me == 0 || entry.uid == me) {
            c = c.push(
                self.caption(self.tr_label("Only the owner can change these rights."))
                    .color(self.design.danger),
            );
        }
        // Rétablir et Appliquer n'apparaissent qu'une fois un droit changé :
        // grisés, ils se confondaient avec des boutons actifs.
        let changed = state.changed();
        if changed {
            c = c.push(
                row![
                    self.button(
                        self.body(self.tr_label("Reset")),
                        (!state.busy).then_some(info_act(InfoAction::ResetMode)),
                        false,
                    ),
                    self.button(
                        self.body(self.tr_label("Apply")),
                        editable.then_some(info_act(InfoAction::ApplyMode)),
                        true,
                    ),
                ]
                .spacing(8),
            );
        }
        if let Some(message) = self.info_message(state) {
            c = c.push(message);
        }
        c.into()
    }

    /// Compression : la compression transparente de Btrfs, propre à
    /// l'élément ou celle du volume ; puis faire une archive.
    fn info_compression(self, browser: &'a Browser) -> El<'a> {
        let state = &browser.info;
        let mut c = column![].spacing(11).width(Fill);
        if let Some(fs) = &state.compression {
            c = c.push(self.info_field("File system", self.body(fs.fs.as_str())));
            if fs.btrfs() {
                let current = match fs.property.as_deref() {
                    None => format!(
                        "{} ({})",
                        self.tr_label("Follows the volume"),
                        fs.volume
                            .as_deref()
                            .unwrap_or(self.tr_label("no compression"))
                    ),
                    Some("none" | "no") => self.tr_label("Off").to_owned(),
                    Some(algo) => algo.to_owned(),
                };
                c = c.push(self.info_field("Transparent compression", self.body(current)));
                let chosen = fs
                    .property
                    .as_deref()
                    .map(|algo| algo.split(':').next().unwrap_or(algo));
                let mut choices = row![].spacing(4);
                let choice = |label: &'static str, algo: Option<&'static str>, on: bool| {
                    self.button(
                        self.body(self.tr_label(label)),
                        (!state.busy).then_some(info_act(InfoAction::Compression(algo))),
                        on,
                    )
                };
                choices = choices.push(choice("Volume default", None, chosen.is_none()));
                for algo in info::ALGORITHMS {
                    choices = choices.push(choice(algo, Some(algo), chosen == Some(algo)));
                }
                choices = choices.push(choice(
                    "None",
                    Some("none"),
                    matches!(chosen, Some("none" | "no")),
                ));
                c = c.push(choices.wrap().vertical_spacing(4)).push(self.caption(
                    self.tr_label(
                        "Applies to data written from now on; a folder passes it on to the items created inside.",
                    ),
                ));
                match (fs.effective(), fs.tool) {
                    (Some(algo), true) => {
                        c = c
                            .push(self.button(
                                self.body(format!(
                                    "{} ({algo})",
                                    self.tr_label("Recompress existing data")
                                )),
                                (!state.busy).then_some(info_act(InfoAction::Recompress)),
                                false,
                            ))
                            .push(self.caption(self.tr_label(
                                "Rewrites the data: space shared with snapshots is duplicated.",
                            )));
                    }
                    (Some(_), false) => {
                        c = c.push(self.caption(
                            self.tr_label("Install btrfs-progs to recompress existing data."),
                        ));
                    }
                    (None, _) => {}
                }
            } else {
                c =
                    c.push(self.caption(
                        self.tr_label("Transparent compression needs a Btrfs file system."),
                    ));
            }
        }
        if let Some(message) = self.info_message(state) {
            c = c.push(message);
        }
        c = c
            .push(self.rule())
            .push(self.caption(self.tr_label("Archive")));
        if self.app.settings.plugins.archive {
            let mut line = row![self.control(
                "Compress…",
                Action::Panel(PanelAction::Form(TextCommand::Compress))
            )]
            .spacing(8);
            let slot = browser.tab().slot();
            let archives = slot.entries.iter().any(|entry| {
                slot.selected.contains(&entry.path)
                    && !entry.is_dir()
                    && crate::archive::is_archive(&entry.path)
            });
            if archives {
                line = line.push(self.control("Extract here", Action::File(FileAction::Extract)));
            }
            c = c.push(line);
        } else {
            c = c.push(
                self.caption(self.tr_label("Turn on the Compression plugin to create archives.")),
            );
        }
        c.into()
    }

    /// Sauvegarde : chaque élément est-il dans la sauvegarde de hyprdesk,
    /// et par quel dossier ; l'ajouter, le retirer, voir ses versions.
    fn info_backup(self, browser: &'a Browser) -> El<'a> {
        let backup = &self.app.backup;
        let mut c = column![].spacing(11).width(Fill);
        if !self.app.settings.plugins.backup {
            return c
                .push(
                    self.caption(
                        self.tr_label("Turn on the Backup plugin to back up these items."),
                    ),
                )
                .push(self.control("Plugins", Action::Service(ServiceAction::Plugins)))
                .into();
        }
        if !backup.available {
            return c
                .push(self.caption(self.tr_label("Backup needs hyprdesk, which is not installed.")))
                .into();
        }
        c = c.push(
            self.caption(self.tr_label("Hyprdesk includes these items in its configured backups.")),
        );
        if !backup.listed {
            return c.push(self.caption(self.tr_label("Loading…"))).into();
        }
        let paths = &browser.info.paths;
        let mut missing = false;
        for path in paths.iter().take(8) {
            let (status, remove): (Cow<'a, str>, Option<Action>) =
                match info::backed_up(&backup.sources, path) {
                    Some(source) if source == path => (
                        self.tr_label("Backed up").into(),
                        Some(info_act(InfoAction::RemoveFromBackup(path.clone()))),
                    ),
                    Some(source) => (
                        format!(
                            "{} {}",
                            self.tr_label("Backed up with"),
                            display_name(source)
                        )
                        .into(),
                        None,
                    ),
                    None => {
                        missing = true;
                        (self.tr_label("Not backed up").into(), None)
                    }
                };
            let mut line = row![
                container(self.ellipsized(display_name(path), path.to_str().unwrap_or_default()))
                    .width(Fill),
                self.caption(status),
            ]
            .spacing(8)
            .align_y(Alignment::Center);
            if let Some(remove) = remove {
                line = line.push(self.button(
                    self.body(self.tr_label("Remove")),
                    (!backup.busy).then_some(remove),
                    false,
                ));
            }
            c = c.push(line);
        }
        if paths.len() > 8 {
            c = c.push(self.caption(format!("+{}", paths.len() - 8)));
        }
        missing |= paths
            .iter()
            .skip(8)
            .any(|path| info::backed_up(&backup.sources, path).is_none());
        let mut buttons = row![].spacing(8);
        if missing {
            buttons = buttons.push(self.button(
                self.body(self.tr_label("Add to Hyprdesk backup")),
                (!backup.busy).then_some(info_act(InfoAction::AddToBackup)),
                true,
            ));
        }
        buttons = buttons.push(self.control(
            "Time Machine (Backup)",
            Action::Service(ServiceAction::TimeMachine),
        ));
        c = c.push(buttons.wrap().vertical_spacing(4));
        if backup.busy {
            c = c.push(self.caption(self.tr_label("Updating…")));
        }
        if let Some(status) = &browser.status {
            c = c.push(self.body(status.as_str()).color(self.design.danger));
        }
        c.into()
    }
}

fn info_act(action: InfoAction) -> Action {
    Action::Panel(PanelAction::Info(action))
}

/// « 12 fichiers · 3 dossiers ».
fn contents_line(lang: Lang, files: u64, dirs: u64) -> String {
    let files = crate::occupancy::files(lang, files);
    match (lang.french(), dirs) {
        (_, 0) => files,
        (false, 1) => format!("{files} · 1 folder"),
        (false, n) => format!("{files} · {n} folders"),
        (true, 1) => format!("{files} · 1 dossier"),
        (true, n) => format!("{files} · {n} dossiers"),
    }
}
