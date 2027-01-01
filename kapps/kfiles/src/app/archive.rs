//! Fenêtre d'archive (MLG-592) : ouvrir une archive en montre le contenu ;
//! on y coche ce qu'on extrait, et où.

use super::*;
use crate::archive_content::{self, Listing};
use crate::browser::{ArchiveAction, ArchiveNotice, ArchiveState, ArchiveView};

/// Échec d'une lecture : verrouillée (et si le mot de passe était faux), ou
/// l'erreur de l'outil.
pub type ListError = (Option<bool>, String);

impl App {
    /// Ouvre la fenêtre d'une archive, ou lève celle déjà ouverte.
    pub(super) fn open_archive(&mut self, browser: window::Id, path: PathBuf) -> Task<Message> {
        if let Some((&id, _)) = self.archives.iter().find(|(_, view)| view.path == path) {
            return self.bring_front(id);
        }
        let (id, open) = window::open(window_settings(
            Size::new(860., 620.),
            crate::desktop::ARCHIVE_ID,
        ));
        let destination = path
            .parent()
            .map(|p| p.display().to_string())
            .unwrap_or_default();
        self.archives.insert(
            id,
            ArchiveView {
                path,
                browser,
                state: ArchiveState::Loading,
                expanded: HashSet::new(),
                selected: HashSet::new(),
                destination,
                password: Default::default(),
                ask_password: false,
                notice: None,
                generation: 0,
            },
        );
        Task::batch([open.map(|_| Message::Noop), self.list_archive(id)])
    }

    fn list_archive(&mut self, id: window::Id) -> Task<Message> {
        let Some(view) = self.archives.get_mut(&id) else {
            return Task::none();
        };
        view.generation += 1;
        view.state = ArchiveState::Loading;
        let (path, password, generation) =
            (view.path.clone(), view.password.clone(), view.generation);
        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || {
                    let password = Some(password.get()).filter(|p| !p.is_empty());
                    archive_content::list(&path, password, &crate::fs::Signal::default()).map_err(
                        |e| {
                            (
                                crate::archive::locked(&e).map(|lock| lock.wrong),
                                e.to_string(),
                            )
                        },
                    )
                })
                .await
                .unwrap_or_else(|e| Err((None, e.to_string())))
            },
            move |result| Message::ArchiveListed(id, generation, result),
        )
    }

    pub(super) fn archive_listed(
        &mut self,
        id: window::Id,
        generation: u64,
        result: Result<Listing, ListError>,
    ) -> Task<Message> {
        let Some(view) = self.archives.get_mut(&id) else {
            return Task::none();
        };
        if view.generation != generation {
            return Task::none();
        }
        view.state = match result {
            Ok(listing) => {
                // Contenu chiffré (zip) : le mot de passe servira à extraire.
                view.ask_password |= listing.encrypted();
                let tree = archive_content::Tree::build(&listing.members);
                // Un seul dossier à la racine : déplié d'emblée.
                if let [only] = tree.root().children.as_slice()
                    && tree.nodes[*only].folder
                {
                    view.expanded.insert(tree.nodes[*only].path.clone());
                }
                ArchiveState::Ready {
                    tree: Arc::new(tree),
                    truncated: listing.truncated,
                }
            }
            Err((Some(wrong), _)) => {
                view.ask_password = true;
                ArchiveState::Locked { wrong }
            }
            Err((None, error)) => ArchiveState::Failed(error),
        };
        // Verrouillée : le mot de passe se tape aussitôt.
        if matches!(view.state, ArchiveState::Locked { .. }) {
            return focus_input(input_id(id, "archive-password"));
        }
        Task::none()
    }

    pub(super) fn archive_action(&mut self, id: window::Id, action: Action) -> Task<Message> {
        let action = match action {
            Action::Archive(action) => action,
            Action::Panel(PanelAction::Dismiss) => return window::close(id),
            _ => return Task::none(),
        };
        let Some(view) = self.archives.get_mut(&id) else {
            return Task::none();
        };
        let tree = match &view.state {
            ArchiveState::Ready { tree, .. } => Some(tree.clone()),
            _ => None,
        };
        match action {
            ArchiveAction::Toggle(path) => {
                if !view.expanded.remove(&path) {
                    view.expanded.insert(path);
                }
            }
            ArchiveAction::Check(path, on) => {
                if let Some(tree) = tree {
                    if on {
                        tree.check(&mut view.selected, &path);
                    } else {
                        tree.uncheck(&mut view.selected, &path);
                    }
                }
            }
            ArchiveAction::All(on) => {
                view.selected.clear();
                if on && let Some(tree) = tree {
                    let root = tree.root();
                    view.selected
                        .extend(root.children.iter().map(|&c| tree.nodes[c].path.clone()));
                }
            }
            ArchiveAction::Destination(value) => view.destination = value,
            ArchiveAction::Choose => {
                let title = self.lang.get("Extract to").to_owned();
                let current = Some(PathBuf::from(view.destination.trim()));
                return Task::perform(crate::portal::choose_folder(title, current), move |r| {
                    Message::Act(id, Action::Archive(ArchiveAction::Chosen(r)))
                });
            }
            ArchiveAction::Chosen(result) => match result {
                Ok(Some(path)) => view.destination = path.display().to_string(),
                Ok(None) => {}
                Err(error) => {
                    view.notice = Some(ArchiveNotice::Failed(format!(
                        "{} · {error}",
                        self.lang.get("No folder chooser: type the path")
                    )));
                }
            },
            ArchiveAction::Password(password) => view.password = password,
            ArchiveAction::Unlock => {
                if matches!(view.state, ArchiveState::Locked { .. }) {
                    return self.list_archive(id);
                }
            }
            ArchiveAction::Extract(selection) => {
                let Some(tree) = tree else {
                    return Task::none();
                };
                let members = if selection {
                    let members = tree.selection(&view.selected);
                    if members.is_empty() {
                        return Task::none();
                    }
                    members
                } else {
                    Vec::new()
                };
                let destination = destination_path(&view.destination, &self.roots.home);
                let Some(destination) = destination else {
                    view.notice = Some(ArchiveNotice::Failed(
                        self.lang.get("Choose a folder to extract to").to_owned(),
                    ));
                    return Task::none();
                };
                view.notice = Some(ArchiveNotice::Started(destination.clone()));
                let password = Some(view.password.clone()).filter(|p| !p.get().is_empty());
                let archive = view.path.clone();
                return self.enqueue(Operation::ExtractPart {
                    archive,
                    members,
                    destination,
                    password,
                });
            }
            ArchiveAction::Reveal(path) => {
                let browser = view.browser;
                if self.browsers.contains_key(&browser) {
                    let front = self.bring_front(browser);
                    let reveal = self.with_browser(browser, |app, state| {
                        let mode = app.mode_elsewhere(state);
                        app.push_tab(browser, state, Place::Local(path), mode)
                    });
                    return Task::batch([reveal, front]);
                }
                let tab = self.new_tab(Place::Local(path), self.settings.default_mode);
                return self.new_browser(vec![tab], 0);
            }
        }
        Task::none()
    }

    /// Fin d'une extraction partie d'une fenêtre d'archive : elle le dit.
    pub(super) fn archive_job_done(&mut self, operation: &Operation, outcome: &Outcome) {
        let Operation::ExtractPart {
            archive,
            destination,
            ..
        } = operation
        else {
            return;
        };
        for view in self.archives.values_mut().filter(|v| &v.path == archive) {
            view.notice = Some(if let Some(error) = outcome.errors.first() {
                ArchiveNotice::Failed(error.clone())
            } else if outcome.cancelled {
                ArchiveNotice::Failed(self.lang.get("Cancelled").to_owned())
            } else {
                ArchiveNotice::Done(destination.clone())
            });
            view.ask_password |= outcome.wrong_password
                || outcome
                    .errors
                    .iter()
                    .any(|e| e.contains("Password required"));
        }
    }
}

/// Le dossier saisi : `~` développé ; relatif ou vide, rien.
pub fn destination_path(value: &str, home: &Path) -> Option<PathBuf> {
    let value = value.trim();
    let path = if value == "~" {
        home.to_path_buf()
    } else if let Some(rest) = value.strip_prefix("~/") {
        home.join(rest)
    } else {
        PathBuf::from(value)
    };
    path.is_absolute().then_some(path)
}
