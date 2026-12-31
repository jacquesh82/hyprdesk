//! Étiquettes.

use super::*;

impl App {
    pub(super) fn tags_action(
        &mut self,
        id: window::Id,
        browser: &mut Browser,
        action: TagAction,
    ) -> Task<Message> {
        match action {
            TagAction::Tags => {
                browser.status = None;
                let paths = selected_paths(browser);
                let tab = browser.tab().id;
                let db = self.roots.data.join("tags.sqlite");
                browser.dialog = Some(Dialog::Tags {
                    value: String::new(),
                    common: None,
                    rename: None,
                });
                return Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || {
                            let store = crate::metadata::Store::open(&db, false)?;
                            let mut common: Option<std::collections::HashSet<String>> = None;
                            for path in paths {
                                let tags = store.get(&path)?;
                                if let Some(common) = &mut common {
                                    common.retain(|id| tags.contains(id));
                                } else {
                                    common = Some(tags.into_iter().collect());
                                }
                            }
                            Ok(common.unwrap_or_default())
                        })
                        .await
                        .map_err(|error| error.to_string())?
                    },
                    move |values| Message::TagsLoaded(id, tab, values),
                );
            }
            TagAction::TagInput(input) => {
                if let Some(Dialog::Tags { value, .. }) = &mut browser.dialog {
                    *value = input;
                }
            }
            TagAction::SaveTag => {
                let Some(Dialog::Tags {
                    value,
                    rename,
                    common: Some(_),
                    ..
                }) = &browser.dialog
                else {
                    return Task::none();
                };
                let name = value.trim();
                if name.is_empty()
                    || name.len() > 64
                    || name.contains('"')
                    || name.chars().any(char::is_control)
                    || self.settings.tags.iter().any(|tag| {
                        Some(&tag.id) != rename.as_ref() && tag.name.eq_ignore_ascii_case(name)
                    })
                {
                    browser.status = Some(self.lang.get("Choose a unique tag name").into());
                    return Task::none();
                }
                let paths = selected_paths(browser);
                let job = if let Some(rename) = rename {
                    if let Some(tag) = self.settings.tags.iter_mut().find(|tag| &tag.id == rename) {
                        tag.name = name.to_owned();
                    }
                    Task::none()
                } else {
                    let tag = crate::metadata::Tag::new(name.to_owned(), self.settings.tags.len());
                    let job = self.enqueue(Operation::Tags {
                        paths,
                        db: self.roots.data.join("tags.sqlite"),
                        tag: tag.id.clone(),
                        set: true,
                    });
                    self.settings.tags.push(tag);
                    job
                };
                browser.dialog = None;
                return Task::batch([job, self.save_settings(id)]);
            }
            TagAction::ToggleTag(tag) => {
                if let Some(Dialog::Tags {
                    common: Some(common),
                    ..
                }) = &browser.dialog
                {
                    let set = !common.contains(&tag);
                    let paths = selected_paths(browser);
                    browser.dialog = None;
                    return self.enqueue(Operation::Tags {
                        paths,
                        db: self.roots.data.join("tags.sqlite"),
                        tag,
                        set,
                    });
                }
            }
            TagAction::RemoveTag(tag) => {
                self.settings.tags.retain(|item| item.id != tag);
                return self.save_settings(id);
            }
            TagAction::RenameTag(tag) => {
                if let Some(name) = self
                    .settings
                    .tags
                    .iter()
                    .find(|item| item.id == tag)
                    .map(|item| item.name.clone())
                {
                    browser.dialog = Some(Dialog::Tags {
                        value: name,
                        common: Some(Default::default()),
                        rename: Some(tag),
                    });
                    return focus_input(input_id(id, "tag"));
                }
            }
        }
        Task::none()
    }
}
