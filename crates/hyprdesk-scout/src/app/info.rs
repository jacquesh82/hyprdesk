//! Fenêtre Informations en onglets (MLG-732) : contenu d'une sélection,
//! droits, compression et sauvegarde.

use super::*;
use crate::info::{self, Page};

impl App {
    /// Remet l'état des Informations sur la sélection du moment, si elle a
    /// changé : droits relus, compression relue, contenu d'une sélection
    /// multiple recompté, liste des sauvegardes demandée une fois.
    pub(super) fn sync_info(&mut self, id: window::Id, browser: &mut Browser) -> Task<Message> {
        if !matches!(browser.dialog, Some(Dialog::Properties)) {
            return Task::none();
        }
        let mut tasks = Vec::new();
        if self.settings.plugins.backup
            && self.backup.available
            && !self.backup.busy
            && !self.backup.listed
        {
            tasks.push(self.backup_selection(id, browser, backup::Request::List, false));
        }
        let paths = selected_paths(browser);
        if paths == browser.info.paths {
            return Task::batch(tasks);
        }
        browser.info.reset(paths.clone());
        if paths.len() > 1 {
            let generation = self.id();
            let cancel = Cancel::default();
            browser.info.generation = generation;
            browser.info.cancel = Some(cancel.clone());
            tasks.push(Task::perform(
                async move {
                    tokio::task::spawn_blocking(move || info::summarize(&paths, &cancel))
                        .await
                        .ok()
                        .flatten()
                },
                move |result| Message::InfoSummary {
                    window: id,
                    generation,
                    result,
                },
            ));
        }
        Task::batch(tasks)
    }

    pub(super) fn info_action(
        &mut self,
        id: window::Id,
        browser: &mut Browser,
        action: InfoAction,
    ) -> Task<Message> {
        let state = &mut browser.info;
        match action {
            InfoAction::Page(page) => {
                state.page = page;
                state.message = None;
            }
            InfoAction::Toggle(bit) => {
                if !state.busy {
                    state.mode ^= bit & 0o777;
                    state.message = None;
                }
            }
            InfoAction::Recursive(on) => state.recursive = on,
            InfoAction::ResetMode => {
                state.mode = state.original;
                state.recursive = false;
                state.message = None;
            }
            InfoAction::ApplyMode => {
                if state.busy || state.paths.is_empty() || !state.changed() {
                    return Task::none();
                }
                state.busy = true;
                state.message = None;
                let (paths, mode, recursive) = (state.paths.clone(), state.mode, state.recursive);
                let lang = self.lang;
                return Task::perform(
                    async move {
                        let cancel = std::sync::atomic::AtomicBool::new(false);
                        let done = tokio::task::spawn_blocking(move || {
                            info::apply_mode(&paths, mode, recursive, &cancel)
                        })
                        .await
                        .map_err(|error| error.to_string())?;
                        applied(lang, done)
                    },
                    move |result| Message::InfoDone { window: id, result },
                );
            }
            InfoAction::Compression(algo) => {
                if state.busy || state.paths.is_empty() {
                    return Task::none();
                }
                let lang = self.lang;
                let chosen = match algo {
                    None => lang.get("Volume default"),
                    Some("none") => lang.get("None"),
                    Some(algo) => algo,
                };
                let result = info::set_compression(&state.paths, algo).map(|_| {
                    let colon = if lang.french() { " :" } else { ":" };
                    format!("{}{colon} {chosen}", lang.get("Compression set"))
                });
                let paths = state.paths.clone();
                state.reset(paths);
                state.message = Some(result);
            }
            InfoAction::Recompress => {
                let algo = state
                    .compression
                    .as_ref()
                    .and_then(|c| c.effective())
                    .map(str::to_owned);
                let Some(algo) = algo.filter(|_| !state.busy && !state.paths.is_empty()) else {
                    return Task::none();
                };
                state.busy = true;
                state.message = None;
                let paths = state.paths.clone();
                let done = self.lang.get("Existing data recompressed.");
                return Task::perform(info::recompress(paths, algo), move |result| {
                    Message::InfoDone {
                        window: id,
                        result: result.map(|()| done.to_owned()),
                    }
                });
            }
            InfoAction::AddToBackup => {
                let paths = state.paths.clone();
                if !paths.is_empty() {
                    return self.backup_selection(id, browser, backup::Request::Add(paths), false);
                }
            }
            InfoAction::RemoveFromBackup(path) => {
                return self.backup_selection(id, browser, backup::Request::Remove(path), false);
            }
        }
        Task::none()
    }

    /// Un geste des Informations a fini : droits et compression relus, son
    /// compte rendu affiché. La liste suit d'elle-même (surveillance).
    pub(super) fn info_done(&mut self, id: window::Id, result: Result<String, String>) {
        if let Some(browser) = self.browsers.get_mut(&id) {
            let paths = browser.info.paths.clone();
            browser.info.reset(paths);
            browser.info.message = Some(result);
        }
    }

    pub(super) fn info_summary(
        &mut self,
        id: window::Id,
        generation: u64,
        result: Option<crate::occupancy::Occupancy>,
    ) {
        if let Some(browser) = self.browsers.get_mut(&id)
            && browser.info.generation == generation
        {
            browser.info.cancel = None;
            browser.info.summary = result;
        }
    }
}

/// Le compte rendu de droits posés.
fn applied(lang: Lang, done: info::Applied) -> Result<String, String> {
    match done.error {
        Some(error) => Err(format!(
            "{} ({} {})",
            error,
            done.failed,
            lang.get("refused")
        )),
        None => Ok(format!("{} {}", done.changed, lang.get("items changed"))),
    }
}

/// L'onglet à montrer : celui choisi s'il a un sens pour la sélection,
/// sinon Général.
pub fn page(browser: &Browser) -> Page {
    let wanted = browser.info.page;
    if pages(browser).contains(&wanted) {
        wanted
    } else {
        Page::General
    }
}

/// Les onglets qui ont un sens pour la sélection : Contenu pour un dossier
/// ou plusieurs éléments ; Droits, Compression et Sauvegarde pour des
/// éléments du disque (pas la corbeille, pas un partage réseau non monté).
pub fn pages(browser: &Browser) -> Vec<Page> {
    let tab = browser.tab();
    let slot = tab.slot();
    let local = matches!(tab.place(), Place::Local(_));
    let selected: Vec<&Entry> = slot
        .entries
        .iter()
        .filter(|entry| slot.selected.contains(&entry.path))
        .collect();
    let mut pages = vec![Page::General];
    if selected.is_empty() {
        return pages;
    }
    if selected.len() > 1 || selected.iter().any(|entry| entry.is_dir() && !entry.link) {
        pages.push(Page::Contents);
    }
    if local && selected.iter().all(|entry| entry.trash.is_none()) {
        pages.extend([Page::Permissions, Page::Compression, Page::Backup]);
    }
    pages
}
