//! Navigation, barre d'adresse et recherche.

use super::*;

impl App {
    pub(super) fn nav_action(
        &mut self,
        id: window::Id,
        browser: &mut Browser,
        action: NavAction,
    ) -> Task<Message> {
        match action {
            NavAction::Navigate(route) => return self.navigate(id, browser, route.into(), true),
            NavAction::Reveal(path) => {
                let Some(parent) = path.parent().map(Path::to_path_buf) else {
                    return Task::none();
                };
                if matches!(browser.dialog, Some(Dialog::Properties)) {
                    browser.dialog = None;
                }
                let load = self.navigate(id, browser, Place::Local(parent), true);
                // Lu quand la liste arrive : l'élément y est sélectionné.
                browser.tab_mut().reveal = Some(path);
                return load;
            }
            NavAction::Back | NavAction::Forward => {
                let tab = browser.tab_mut();
                let reverse = matches!(action, NavAction::Back);
                let next = if reverse {
                    tab.back.pop()
                } else {
                    tab.forward.pop()
                };
                if let Some(place) = next {
                    let old = tab.place().clone();
                    if reverse {
                        tab.forward.push(old);
                    } else {
                        tab.back.push(old);
                    }
                    return self.navigate(id, browser, place, false);
                }
            }
            NavAction::Parent => {
                let next = match browser.tab().place() {
                    Place::Local(path) => {
                        path.parent().map(|path| Place::Local(path.to_path_buf()))
                    }
                    Place::Search { root, .. } => Some(Place::Local(root.clone())),
                    Place::Trash | Place::Recent => Some(Place::Local(self.roots.home.clone())),
                };
                if let Some(place) = next {
                    return self.navigate(id, browser, place, true);
                }
            }
            NavAction::Reload => {
                self.storage.mounts = fs::mounts();
                return self.refresh(id, browser);
            }
            action @ (NavAction::OpenVolume(_) | NavAction::UnmountVolume(_)) => {
                let (volume, mount) = match action {
                    NavAction::OpenVolume(volume) => (volume, true),
                    NavAction::UnmountVolume(volume) => (volume, false),
                    _ => unreachable!(),
                };
                if !self.storage.jobs.insert(volume.clone()) {
                    return Task::none();
                }
                browser.status = Some(
                    self.lang
                        .get(if mount {
                            "Opening volume…"
                        } else {
                            "Unmounting volume…"
                        })
                        .into(),
                );
                let missing = self
                    .lang
                    .get("This volume is no longer available")
                    .to_owned();
                let timeout = self.lang.get("The volume operation timed out").to_owned();
                let target = volume.clone();
                return Task::perform(
                    udisks::change(volume, mount, missing, timeout),
                    move |result| Message::VolumeReady(id, target.clone(), result),
                );
            }
            NavAction::Hidden => {
                self.settings.show_hidden = !self.settings.show_hidden;
                return Task::batch([self.refresh(id, browser), self.save_settings(id)]);
            }
            NavAction::EditPath => {
                browser.dialog = None;
                browser.path_input = Some(
                    browser
                        .primary_path(&self.roots.home)
                        .to_string_lossy()
                        .into_owned(),
                );
                browser.path_completions.clear();
                browser.path_pick = None;
                return focus_input(input_id(id, "path"));
            }
            NavAction::PathInput(value) => {
                browser.path_input = Some(value.clone());
                return self.path_completions(id, browser, value);
            }
            NavAction::PathComplete(index) => {
                let Some(value) = browser.path_input.clone() else {
                    return Task::none();
                };
                let Some(done) = crate::complete::tab(
                    &value,
                    &browser.path_completions,
                    index.or(browser.path_pick),
                ) else {
                    return Task::none();
                };
                browser.path_input = Some(done.clone());
                let field = input_id(id, "path");
                return Task::batch([
                    operation::focus(field.clone()).chain(operation::move_cursor_to_end(field)),
                    self.path_completions(id, browser, done),
                ]);
            }
            NavAction::PathPick(delta) => {
                browser.path_pick =
                    crate::complete::step(browser.path_pick, browser.path_completions.len(), delta);
            }
            NavAction::SubmitPath => {
                // Une proposition choisie aux flèches : c'est elle qu'on ouvre.
                if let (Some(input), Some(chosen)) = (
                    browser.path_input.as_mut(),
                    browser
                        .path_pick
                        .and_then(|i| browser.path_completions.get(i)),
                ) {
                    *input = chosen.clone();
                }
                browser.path_completions.clear();
                browser.path_pick = None;
                if let Some(value) = browser.path_input.take() {
                    if let Some((scheme, _)) = value.trim().split_once("://")
                        && let Some(protocol) =
                            Protocol::ALL.into_iter().find(|p| p.matches(scheme))
                    {
                        if !self.settings.plugins.network.contains(&protocol) {
                            let task =
                                self.action(id, browser, Action::Service(ServiceAction::Plugins));
                            browser.status = Some(
                                self.lang
                                    .get("Enable the corresponding network plugin first")
                                    .into(),
                            );
                            return task;
                        }
                        let mut form = NetworkForm::new(protocol);
                        form.address = value;
                        browser.status = None;
                        browser.dialog = Some(Dialog::Connect(form));
                        return focus_input(input_id(id, "server"));
                    }
                    let path = parse_path(
                        value.as_ref(),
                        &browser.primary_path(&self.roots.home),
                        &self.roots.home,
                    );
                    return Task::perform(
                        async move {
                            tokio::task::spawn_blocking(move || {
                                fs::entry(path).map_err(|e| e.to_string())
                            })
                            .await
                            .map_err(|e| e.to_string())?
                        },
                        move |result| Message::Opened(id, result, OpenTarget::Current),
                    );
                }
            }
            NavAction::FocusSearch => {
                browser.dialog = None;
                browser.show_search = true;
                return focus_input(input_id(id, "search"));
            }
            NavAction::SearchInput(value) => browser.search_input = value,
            NavAction::SubmitSearch => {
                let root = browser.primary_path(&self.roots.home);
                let place = self.search_place(root, &browser.search_input);
                return self.navigate(id, browser, place, true);
            }
            NavAction::SaveSearch => {
                if let Place::Search { query, .. } = browser.tab().place() {
                    browser.dialog = Some(Dialog::Text {
                        command: TextCommand::SaveSearch,
                        value: query.clone(),
                    });
                    return focus_input(input_id(id, "form"));
                }
            }
            NavAction::RemoveSearch(index) => {
                if index < self.settings.smart.len() {
                    self.settings.smart.remove(index);
                    return self.save_settings(id);
                }
            }
        }
        Task::none()
    }
}
