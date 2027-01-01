//! Fenêtre d'archive (MLG-592) : le contenu en arbre, des cases à cocher,
//! la destination et l'extraction.

use super::*;
use crate::archive_content::Tree;
use crate::browser::{ArchiveAction, ArchiveNotice, ArchiveState, ArchiveView};
use iced::widget::{checkbox, column};
use std::collections::HashSet;

/// Lignes montées au plus (un dossier de cent mille fichiers déplié).
const ROWS: usize = 3000;
/// Retrait par niveau.
const INDENT: f32 = 18.;

impl<'a> Ui<'a> {
    fn archive_act(self, action: ArchiveAction) -> Message {
        self.act(Action::Archive(action))
    }

    pub(super) fn archive(self, view: &'a ArchiveView) -> El<'a> {
        let d = self.design;
        let name = view
            .path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let summary = match &view.state {
            ArchiveState::Ready { tree, truncated } => {
                let root = tree.root();
                let mut s = format!(
                    "{} {} · {}",
                    root.files,
                    self.tr_label(if root.files == 1 { "file" } else { "files" }),
                    byte_size(root.size)
                );
                if *truncated {
                    s.push_str(&format!(" · {}", self.tr_label("list truncated")));
                }
                s
            }
            _ => String::new(),
        };
        let header = row![
            file_icon(Kind::Archive, 29.),
            column![one_line(name, self.size() + 3.), self.caption(summary)]
                .spacing(3)
                .width(Fill),
            self.control("Close", Action::Panel(PanelAction::Dismiss)),
        ]
        .spacing(10)
        .align_y(Alignment::Center)
        .padding([9, 12]);
        let body: El<'a> = match &view.state {
            ArchiveState::Loading => container(self.caption(self.tr_label("Reading the archive…")))
                .center(Fill)
                .into(),
            ArchiveState::Failed(error) => container(self.body(error.clone()).color(d.danger))
                .center(Fill)
                .padding(20)
                .into(),
            ArchiveState::Locked { wrong } => self.archive_locked(view, *wrong),
            ArchiveState::Ready { tree, .. } => self.archive_tree(view, tree),
        };
        let footer: El<'a> = match &view.state {
            ArchiveState::Ready { tree, .. } => self.archive_footer(view, tree),
            _ => Space::new().into(),
        };
        self.panel(
            column![header, self.rule(), body, self.rule(), footer].height(Fill),
            d.surface,
            13.,
        )
        .width(Fill)
        .height(Fill)
        .into()
    }

    fn archive_locked(self, view: &'a ArchiveView, wrong: bool) -> El<'a> {
        let mut c = column![
            self.body(self.tr_label("This archive is protected by a password.")),
            text_input(self.tr_label("Password"), view.password.get())
                .id(input_id(self.id, "archive-password"))
                .on_input(move |value| {
                    self.archive_act(ArchiveAction::Password(crate::backend::Password::new(
                        value,
                    )))
                })
                .on_submit(self.archive_act(ArchiveAction::Unlock))
                .secure(true)
                .padding(8)
                .size(self.size())
                .font(self.design.typography.body),
        ]
        .spacing(9)
        .max_width(420);
        if wrong {
            c = c.push(
                self.body(self.tr_label("Wrong password. Try again."))
                    .color(self.design.danger),
            );
        }
        c = c.push(row![
            Space::new().width(Fill),
            self.button(
                self.body(self.tr_label("Open")),
                (!view.password.get().is_empty()).then_some(Action::Archive(ArchiveAction::Unlock)),
                true
            )
        ]);
        container(c).center(Fill).padding(20).into()
    }

    fn archive_tree(self, view: &'a ArchiveView, tree: &'a Tree) -> El<'a> {
        let d = self.design;
        let selected = &view.selected;
        let all = !tree.root().children.is_empty()
            && tree
                .root()
                .children
                .iter()
                .all(|&c| tree.checked(selected, &tree.nodes[c].path));
        let heading = row![
            checkbox(all)
                .on_toggle(move |on| self.archive_act(ArchiveAction::All(on)))
                .size(14),
            self.caption(self.tr_label("Name")).width(Fill),
            self.caption(self.tr_label("Size"))
                .width(90)
                .align_x(iced::alignment::Horizontal::Right),
            self.caption(self.tr_label("Modified")).width(150),
        ]
        .spacing(8)
        .align_y(Alignment::Center)
        .padding([6, 14]);
        let visible = tree.visible(&view.expanded);
        let mut rows = column![].spacing(1).padding([2, 8]);
        for &i in visible.iter().take(ROWS) {
            let node = &tree.nodes[i];
            let checked = tree.checked(selected, &node.path);
            let path = node.path.clone();
            let toggle = {
                let path = path.clone();
                move |on| self.archive_act(ArchiveAction::Check(path.clone(), on))
            };
            let expander: El<'a> = if node.folder {
                let open = view.expanded.contains(&node.path);
                self.button(
                    glyph(if open { "down" } else { "chevron" }, 11., d.muted),
                    Some(Action::Archive(ArchiveAction::Toggle(path.clone()))),
                    false,
                )
                .padding([3, 4])
                .into()
            } else {
                Space::new().width(19).into()
            };
            let icon = file_icon(
                if node.folder {
                    Kind::Directory
                } else {
                    crate::fs::kind_of_name(Path::new(&node.name))
                },
                17.,
            );
            // Le nom : un dossier se déplie, un fichier se coche.
            let name_action = if node.folder {
                ArchiveAction::Toggle(path.clone())
            } else {
                ArchiveAction::Check(path.clone(), !checked)
            };
            let mut label = node.name.clone();
            if node.encrypted {
                label.push_str(" 🔒");
            }
            let size = if node.folder {
                format!("{} · {}", node.files, byte_size(node.size))
            } else {
                byte_size(node.size)
            };
            rows = rows.push(
                row![
                    checkbox(checked).on_toggle(toggle).size(14),
                    Space::new().width(INDENT * node.depth.saturating_sub(1) as f32),
                    expander,
                    icon,
                    self.button(
                        one_line(label, self.size()),
                        Some(Action::Archive(name_action)),
                        false
                    )
                    .padding([2, 4])
                    .width(Fill),
                    self.caption(size)
                        .width(90)
                        .align_x(iced::alignment::Horizontal::Right),
                    self.caption(node.modified.clone()).width(150),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
            );
        }
        if visible.len() > ROWS {
            rows = rows.push(
                self.caption(format!("+{} …", visible.len() - ROWS))
                    .width(Fill)
                    .align_x(iced::alignment::Horizontal::Center),
            );
        }
        column![
            heading,
            self.rule(),
            scrollable(rows).height(Fill).spacing(8)
        ]
        .height(Fill)
        .into()
    }

    fn archive_footer(self, view: &'a ArchiveView, tree: &'a Tree) -> El<'a> {
        let d = self.design;
        let count = tree.selection(&view.selected).len();
        let field = |placeholder: &'static str, value: &'a str| {
            text_input(self.tr_label(placeholder), value)
                .padding(7)
                .size(self.size())
                .font(d.typography.body)
        };
        let destination = row![
            self.caption(self.tr_label("Extract to")).width(110),
            field("Folder", &view.destination)
                .id(input_id(self.id, "archive-destination"))
                .on_input(move |v| self.archive_act(ArchiveAction::Destination(v)))
                .width(Fill),
            self.control("Choose…", Action::Archive(ArchiveAction::Choose)),
        ]
        .spacing(8)
        .align_y(Alignment::Center);
        let mut c = column![destination].spacing(8).padding([10, 14]);
        if view.ask_password {
            c = c.push(
                row![
                    self.caption(self.tr_label("Password")).width(110),
                    field("Password", view.password.get())
                        .id(input_id(self.id, "archive-password"))
                        .on_input(move |v| {
                            self.archive_act(ArchiveAction::Password(
                                crate::backend::Password::new(v),
                            ))
                        })
                        .secure(true)
                        .width(Fill),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
            );
        }
        let notice: El<'a> = match &view.notice {
            None => Space::new().width(Fill).into(),
            Some(ArchiveNotice::Started(path)) => self
                .caption(format!(
                    "{} {}…",
                    self.tr_label("Extracting to"),
                    path.display()
                ))
                .width(Fill)
                .into(),
            Some(ArchiveNotice::Done(path)) => row![
                self.body(format!(
                    "{} {}",
                    self.tr_label("Extracted to"),
                    path.display()
                ))
                .color(d.accent),
                self.control("Show", Action::Archive(ArchiveAction::Reveal(path.clone()))),
            ]
            .spacing(8)
            .align_y(Alignment::Center)
            .width(Fill)
            .into(),
            Some(ArchiveNotice::Failed(error)) => {
                self.body(error.clone()).color(d.danger).width(Fill).into()
            }
        };
        let selection_label = if count == 0 {
            self.tr_label("Extract selection").to_owned()
        } else {
            format!("{} ({count})", self.tr_label("Extract selection"))
        };
        c.push(
            row![
                notice,
                self.button(
                    self.body(selection_label),
                    (count > 0).then_some(Action::Archive(ArchiveAction::Extract(true))),
                    false
                ),
                self.button(
                    self.body(self.tr_label("Extract all")),
                    Some(Action::Archive(ArchiveAction::Extract(false))),
                    true
                ),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        )
        .into()
    }
}

/// Lignes de l'aperçu d'une archive (lecture seule).
const PREVIEW_ROWS: usize = 400;

impl<'a> Ui<'a> {
    /// L'aperçu d'une archive, dans les Informations et le Coup d'œil
    /// (MLG-592) : tout déplié, en lecture seule ; l'ouvrir mène à sa
    /// fenêtre.
    pub(super) fn archive_preview(
        self,
        entry: &'a Entry,
        tree: &'a Tree,
        truncated: bool,
        locked: bool,
    ) -> El<'a> {
        let d = self.design;
        let open = self.app.settings.plugins.archive.then(|| {
            self.button(
                self.body(self.tr_label("Open archive…")),
                Some(Action::Peek(crate::browser::PeekAction::OpenArchive(
                    entry.path.clone(),
                ))),
                true,
            )
        });
        if locked {
            let mut c = column![
                file_icon(Kind::Archive, 64.),
                self.heading(self.tr_label("Encrypted archive")),
                self.caption(
                    self.tr_label("Its names are encrypted: open it to give the password.")
                ),
            ]
            .spacing(10)
            .align_x(Alignment::Center);
            if let Some(open) = open {
                c = c.push(open);
            }
            return container(c).center(Fill).padding(16).into();
        }
        let root = tree.root();
        let mut summary = format!(
            "{} {} · {} {}",
            root.files,
            self.tr_label(if root.files == 1 { "file" } else { "files" }),
            byte_size(root.size),
            self.tr_label("uncompressed")
        );
        if truncated {
            summary.push_str(&format!(" · {}", self.tr_label("list truncated")));
        }
        let mut top = row![self.caption(summary).width(Fill)]
            .spacing(8)
            .align_y(Alignment::Center);
        if let Some(open) = open {
            top = top.push(open);
        }
        // Tout déplié : chaque dossier compte.
        let all: HashSet<String> = tree
            .nodes
            .iter()
            .filter(|n| n.folder)
            .map(|n| n.path.clone())
            .collect();
        let visible = tree.visible(&all);
        let mut rows = column![].spacing(2);
        for &i in visible.iter().take(PREVIEW_ROWS) {
            let node = &tree.nodes[i];
            let kind = if node.folder {
                Kind::Directory
            } else {
                crate::fs::kind_of_name(Path::new(&node.name))
            };
            rows = rows.push(
                row![
                    Space::new().width(INDENT * node.depth.saturating_sub(1) as f32),
                    file_icon(kind, 15.),
                    one_line(node.name.clone(), self.size() - 1.).width(Fill),
                    self.caption(if node.folder {
                        String::new()
                    } else {
                        byte_size(node.size)
                    }),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
            );
        }
        if visible.len() > PREVIEW_ROWS {
            rows = rows.push(self.caption(format!("+{} …", visible.len() - PREVIEW_ROWS)));
        }
        if visible.is_empty() {
            rows = rows.push(self.caption(self.tr_label("Empty archive")));
        }
        column![
            container(top).padding([8, 14]),
            container(Space::new())
                .height(1)
                .width(Fill)
                .style(move |_| container::Style {
                    background: Some(d.line.into()),
                    ..Default::default()
                }),
            scrollable(container(rows).padding([8, 14]).width(Fill))
                .width(Fill)
                .height(Fill)
                .spacing(6),
        ]
        .height(Fill)
        .into()
    }

    /// Le contenu d'une archive dans les Informations : combien, et ses
    /// premiers éléments.
    pub(super) fn archive_summary(
        self,
        entry: &'a Entry,
        tree: &'a Tree,
        truncated: bool,
        locked: bool,
    ) -> El<'a> {
        let mut c = column![self.caption(self.tr_label("Contents"))].spacing(4);
        if locked {
            c = c.push(self.body(self.tr_label("Encrypted archive")));
        } else {
            let root = tree.root();
            let mut summary = format!(
                "{} {} · {} {}",
                root.files,
                self.tr_label(if root.files == 1 { "file" } else { "files" }),
                byte_size(root.size),
                self.tr_label("uncompressed")
            );
            if truncated {
                summary.push_str(&format!(" · {}", self.tr_label("list truncated")));
            }
            c = c.push(self.body(summary));
            for &i in root.children.iter().take(6) {
                let node = &tree.nodes[i];
                let kind = if node.folder {
                    Kind::Directory
                } else {
                    crate::fs::kind_of_name(Path::new(&node.name))
                };
                c = c.push(
                    row![
                        file_icon(kind, 14.),
                        one_line(node.name.clone(), self.size() - 1.)
                    ]
                    .spacing(6)
                    .align_y(Alignment::Center),
                );
            }
            if root.children.len() > 6 {
                c = c.push(self.caption(format!("+{}", root.children.len() - 6)));
            }
        }
        if self.app.settings.plugins.archive {
            c = c.push(
                self.button(
                    self.body(self.tr_label("Open archive…"))
                        .size(self.size() - 1.),
                    Some(Action::Peek(crate::browser::PeekAction::OpenArchive(
                        entry.path.clone(),
                    ))),
                    false,
                )
                .padding([4, 8]),
            );
        }
        c.into()
    }
}
