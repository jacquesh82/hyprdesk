//! Barre du dialogue Ouvrir / Enregistrer (MLG-597) : nom à enregistrer,
//! filtre, options de l'application, Annuler et le bouton de validation,
//! sous les fichiers d'une fenêtre de choix.

use super::*;
use crate::browser::ChooserAction;
use crate::chooser::Chooser;
use hyprdesk_files::chooser::Method;
use iced::widget::{checkbox, column, pick_list};

/// Une entrée d'une liste déroulante : son indice et son libellé.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Item(usize, String);

impl std::fmt::Display for Item {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.1)
    }
}

impl<'a> Ui<'a> {
    fn chooser_act(self, action: ChooserAction) -> Message {
        self.act(Action::Chooser(action))
    }

    pub(super) fn chooser_bar(self, chooser: &'a Chooser) -> El<'a> {
        let d = self.design;
        let french = self.lang.french();
        let mut lines = column![].spacing(8);
        if chooser.ask.method == Method::Save {
            lines = lines.push(
                row![
                    self.caption(self.tr_label("Name")).width(70),
                    text_input(self.tr_label("File name"), &chooser.name)
                        .id(input_id(self.id, "chooser-name"))
                        .on_input(move |v| self.chooser_act(ChooserAction::Name(v)))
                        .on_submit(self.chooser_act(ChooserAction::Submit))
                        .padding(7)
                        .size(self.size())
                        .font(d.typography.body)
                        .width(Fill),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
            );
        }
        if chooser.ask.method == Method::SaveMany && !chooser.ask.files.is_empty() {
            let names = chooser.ask.files.join(", ");
            lines = lines.push(self.caption(format!(
                "{} {}",
                self.tr_label("Files to save:"),
                short(&names, 120)
            )));
        }
        let mut controls = row![].spacing(10).align_y(Alignment::Center);
        if chooser.ask.filters.len() > 1 {
            let items: Vec<Item> = chooser
                .ask
                .filters
                .iter()
                .enumerate()
                .map(|(i, f)| Item(i, f.name.clone()))
                .collect();
            let selected = chooser.filter.and_then(|i| items.get(i).cloned());
            controls = controls.push(
                pick_list(items, selected, move |item: Item| {
                    self.chooser_act(ChooserAction::Filter(item.0))
                })
                .text_size(self.size())
                .padding([5, 8]),
            );
        }
        for choice in &chooser.choices {
            let key = choice.id.clone();
            if choice.is_check() {
                controls = controls.push(
                    checkbox(choice.value == "true")
                        .label(choice.label.clone())
                        .on_toggle(move |on| {
                            self.chooser_act(ChooserAction::Choice(key.clone(), on.to_string()))
                        })
                        .text_size(self.size()),
                );
            } else {
                let items: Vec<Item> = choice
                    .options
                    .iter()
                    .enumerate()
                    .map(|(i, (_, label))| Item(i, label.clone()))
                    .collect();
                let selected = choice
                    .options
                    .iter()
                    .position(|(id, _)| *id == choice.value)
                    .and_then(|i| items.get(i).cloned());
                let options = choice.options.clone();
                controls = controls.push(
                    row![
                        self.caption(choice.label.clone()),
                        pick_list(items, selected, move |item: Item| {
                            let value = options[item.0].0.clone();
                            self.chooser_act(ChooserAction::Choice(key.clone(), value))
                        })
                        .text_size(self.size())
                        .padding([5, 8]),
                    ]
                    .spacing(6)
                    .align_y(Alignment::Center),
                );
            }
        }
        let notice: El<'a> = match (&chooser.confirm, chooser.notice) {
            (Some(paths), _) => {
                let what = match paths.as_slice() {
                    [one] => one
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default(),
                    many => format!("{} {}", many.len(), self.tr_label("files")),
                };
                row![
                    self.body(format!("{} « {what} » ?", self.tr_label("Replace")))
                        .color(d.danger),
                    self.control("Replace", Action::Chooser(ChooserAction::Replace(true))),
                    self.control("Keep it", Action::Chooser(ChooserAction::Replace(false))),
                ]
                .spacing(8)
                .align_y(Alignment::Center)
                .into()
            }
            (None, Some(text)) => self.body(self.tr_label(text)).color(d.danger).into(),
            (None, None) => Space::new().into(),
        };
        controls = controls.push(Space::new().width(Fill)).push(notice);
        controls = controls
            .push(self.control("Cancel", Action::Chooser(ChooserAction::Cancel)))
            .push(self.button(
                self.body(chooser.ask.accept_label(french)),
                (chooser.confirm.is_none()).then_some(Action::Chooser(ChooserAction::Accept)),
                true,
            ));
        lines = lines.push(controls);
        self.panel(lines.padding([10, 14]), d.surface, 11.)
            .width(Fill)
            .into()
    }
}
