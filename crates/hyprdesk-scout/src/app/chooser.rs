//! Fenêtre de choix du dialogue Ouvrir / Enregistrer (MLG-597) : une
//! fenêtre HyprFiles avec la barre du dialogue, ouverte par
//! `hyprfiles choose` pour le portail de hyprdesk.

use super::*;
use crate::browser::ChooserAction;
use crate::chooser::{Act, CHOOSER_ID, Chooser};
use hyprdesk_files::chooser::{Ask, Reply};

const CHOOSER_SIZE: Size = Size::new(960., 640.);

impl App {
    /// Ouvre la fenêtre d'une demande ; sa socket de réponse reçoit
    /// aussitôt « ouverte ». Socket injoignable : rien n'attend, rien ne
    /// s'ouvre.
    pub(super) fn open_chooser(&mut self, ask: Ask, reply: PathBuf) -> Task<Message> {
        let Ok(stream) = std::os::unix::net::UnixStream::connect(&reply) else {
            return Task::none();
        };
        let folder = ask.start_folder(&self.roots.home);
        let reveal = ask
            .current_file
            .as_deref()
            .and_then(hyprdesk_files::uri::to_path);
        let mut tab = Tab::new(self.id(), Place::Local(folder), self.settings.default_mode);
        tab.reveal = reveal;
        let tab_id = tab.id;
        // Pas de visite guidée dans un dialogue : elle attend la prochaine
        // fenêtre ordinaire.
        let offer = std::mem::take(&mut self.tour_offer);
        let save = ask.method == hyprdesk_files::chooser::Method::Save;
        let task = self.open_browser(vec![tab], 0, CHOOSER_SIZE, CHOOSER_ID, move |id| {
            // Rattachée à l'application, modale pour elle, dès qu'elle est là.
            let attach = window::run(id, |w| hyprdesk_dnd::handles(w))
                .map(move |handles| Message::ChooserWindow(id, handles));
            let focus = if save {
                focus_input(input_id(id, "chooser-name"))
            } else {
                Task::none()
            };
            Task::batch([attach, focus])
        });
        self.tour_offer = offer;
        let Some((&id, browser)) = self.browsers.iter_mut().find(|(_, b)| b.tab().id == tab_id)
        else {
            return task;
        };
        let mut chooser = Chooser::new(ask, Some(stream));
        chooser.send(&Reply::Shown);
        let watch = chooser.watch();
        browser.chooser = Some(Box::new(chooser));
        let gone = match watch {
            Some(watch) => Task::perform(
                async move {
                    tokio::task::spawn_blocking(move || {
                        // Le portail n'écrit rien : la fin de lecture dit
                        // qu'il a renoncé (ou qu'on a répondu).
                        let mut sink = [0u8; 64];
                        let mut watch = watch;
                        while matches!(std::io::Read::read(&mut watch, &mut sink), Ok(n) if n > 0) {
                        }
                    })
                    .await
                },
                move |_| Message::ChooserGone(id),
            ),
            None => Task::none(),
        };
        Task::batch([task, gone])
    }

    /// La fenêtre de choix est ouverte : fille de la fenêtre de
    /// l'application (`parent_window` « wayland:… »), modale pour elle si la
    /// demande le veut. Une application X11 ou sans fenêtre donnée : le
    /// portail la place seulement au-dessus.
    pub(super) fn chooser_window(
        &mut self,
        id: window::Id,
        handles: Option<hyprdesk_dnd::Handles>,
    ) -> Task<Message> {
        #[cfg(target_os = "linux")]
        if let (Some(handles), Some(chooser)) = (
            handles,
            self.browsers.get(&id).and_then(|b| b.chooser.as_ref()),
        ) {
            let parent = chooser
                .ask
                .parent_window
                .trim()
                .strip_prefix("wayland:")
                .map(str::trim)
                .filter(|h| !h.is_empty());
            let toplevel =
                iced_winit::platform::wayland::xdg_toplevel(id).map(|p| p.as_ptr() as usize);
            let modal = chooser.ask.modal && parent.is_some();
            match hyprdesk_dnd::dialog::attach(id, handles, toplevel, parent, modal) {
                Ok(done) if parent.is_some() && !done.parent => {
                    eprintln!("hyprfiles: compositor without xdg-foreign, dialog not attached")
                }
                Ok(_) => {}
                Err(error) => eprintln!("hyprfiles: dialog not attached: {error}"),
            }
        }
        #[cfg(not(target_os = "linux"))]
        let _ = (id, handles);
        Task::none()
    }

    /// Le portail a renoncé : la fenêtre se ferme sans répondre.
    pub(super) fn chooser_gone(&mut self, id: window::Id) -> Task<Message> {
        let Some(chooser) = self.browsers.get_mut(&id).and_then(|b| b.chooser.as_mut()) else {
            return Task::none();
        };
        if !chooser.pending() {
            return Task::none();
        }
        chooser.forget();
        window::close(id)
    }

    pub(super) fn chooser_action(
        &mut self,
        id: window::Id,
        browser: &mut Browser,
        action: ChooserAction,
    ) -> Task<Message> {
        let Some(chooser) = browser.chooser.as_mut() else {
            return Task::none();
        };
        chooser.notice = None;
        match action {
            ChooserAction::Name(name) => {
                chooser.name = name;
                chooser.filled = None;
                chooser.confirm = None;
                Task::none()
            }
            ChooserAction::Filter(index) => {
                if index >= chooser.ask.filters.len() {
                    return Task::none();
                }
                chooser.filter = Some(index);
                let tab = browser.tab_mut();
                let tasks: Vec<_> = (0..tab.slots.len())
                    .map(|slot| self.load(id, tab, slot))
                    .collect();
                Task::batch(tasks)
            }
            ChooserAction::Choice(key, value) => {
                if let Some(choice) = chooser.choices.iter_mut().find(|c| c.id == key) {
                    choice.value = value;
                }
                Task::none()
            }
            ChooserAction::Accept => self.chooser_decide(id, browser, true),
            ChooserAction::Submit => self.chooser_decide(id, browser, false),
            ChooserAction::Cancel => {
                chooser.send(&Reply::Cancelled);
                window::close(id)
            }
            ChooserAction::Replace(true) => match chooser.confirm.take() {
                Some(paths) => self.chooser_answer(id, browser, paths),
                None => Task::none(),
            },
            ChooserAction::Replace(false) => {
                chooser.confirm = None;
                Task::none()
            }
        }
    }

    /// Un fichier ouvert (double clic, Entrée) dans une fenêtre de choix :
    /// il est choisi, avec le reste de la sélection quand on peut en
    /// choisir plusieurs ; à l'enregistrement, son nom est repris.
    pub(super) fn chooser_open_file(
        &mut self,
        id: window::Id,
        browser: &mut Browser,
        entry: Entry,
    ) -> Task<Message> {
        let Some(chooser) = browser.chooser.as_mut() else {
            return Task::none();
        };
        if chooser.ask.method == hyprdesk_files::chooser::Method::Save {
            chooser.name = entry.name.to_string_lossy().into_owned();
            chooser.filled = Some(entry.path);
        }
        self.chooser_decide(id, browser, false)
    }

    /// La sélection a changé : le nom à enregistrer la suit.
    pub(super) fn chooser_follow(browser: &mut Browser) {
        let current = browser.tab().slot().current().cloned();
        if let Some(chooser) = browser.chooser.as_mut() {
            chooser.follow(current.as_ref());
        }
    }

    fn chooser_decide(
        &mut self,
        id: window::Id,
        browser: &mut Browser,
        button: bool,
    ) -> Task<Message> {
        let Some(chooser) = browser.chooser.as_ref() else {
            return Task::none();
        };
        let slot = browser.tab().slot();
        let selection: Vec<&Entry> = slot
            .entries
            .iter()
            .filter(|e| slot.selected.contains(&e.path))
            .collect();
        let act = chooser.decide(
            &slot.place,
            &selection,
            slot.current(),
            button,
            &self.roots.home,
        );
        match act {
            Act::Go(path) => self.navigate(id, browser, Place::Local(path), true),
            Act::Answer(paths) => self.chooser_answer(id, browser, paths),
            Act::Confirm(paths) => {
                if let Some(chooser) = browser.chooser.as_mut() {
                    chooser.confirm = Some(paths);
                }
                Task::none()
            }
            Act::Notice(text) => {
                if let Some(chooser) = browser.chooser.as_mut() {
                    chooser.notice = Some(text);
                }
                Task::none()
            }
        }
    }

    fn chooser_answer(
        &mut self,
        id: window::Id,
        browser: &mut Browser,
        paths: Vec<PathBuf>,
    ) -> Task<Message> {
        let Some(chooser) = browser.chooser.as_mut() else {
            return Task::none();
        };
        let reply = chooser.chosen(&paths);
        chooser.send(&reply);
        // Ce qu'une application ouvre ou enregistre par le dialogue rejoint
        // les récents, sous son nom (les applications iced n'en tiennent pas).
        if chooser.ask.method != hyprdesk_files::chooser::Method::SaveMany && !chooser.ask.directory
        {
            let app = if chooser.ask.app_id.trim().is_empty() {
                "HyprFiles".to_owned()
            } else {
                chooser.ask.app_id.clone()
            };
            super::remember_recent(paths.clone(), (app.clone(), app));
        }
        window::close(id)
    }
}
