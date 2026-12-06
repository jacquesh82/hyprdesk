use crate::keymap::Command;
use crate::{
    backup::{self, Work},
    browser::*,
    cli::Request,
    config::{self, Appearance, Roots, SavedSearch, SavedWindow, Settings},
    fs::{self, Cancel, Listing},
    ipc,
    locale::Lang,
    model::{Entry, Kind, Mode, Place, display_name, encode_path, parse_path, valid_name},
    network::{self, Mount, NetworkForm},
    operations::{self, Collision, Operation, Outcome, Undo},
    plugins::{self, Protocol, SearchBackend},
    preview::{self, Preview, Thumbnails},
    udisks::{self, Change as VolumeChange, Volume, VolumeId},
    watch,
};
use hyprdesk_theme_client::Palette;
use iced::{
    Element, Event, Size, Subscription, Task, Theme, event, keyboard,
    widget::operation::{self, AbsoluteOffset},
    window,
};
use keyboard::{Key, Modifiers, key::Named};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    path::{Path, PathBuf},
    sync::{Arc, atomic::Ordering},
};

#[derive(Debug, Clone)]
pub enum Message {
    Act(window::Id, Action),
    Loaded(window::Id, u64, usize, u64, Result<Listing, String>),
    Previewed(window::Id, u64, u64, PathBuf, Result<Preview, String>),
    Player(window::Id, u64, u64, crate::player::Event),
    Occupied(
        window::Id,
        u64,
        u64,
        PathBuf,
        Result<crate::occupancy::Occupancy, crate::occupancy::Failure>,
    ),
    Thumbnails(
        window::Id,
        u64,
        u64,
        Vec<(preview::Key, Option<iced::widget::image::Handle>)>,
    ),
    Scroll(window::Id, u64, usize, u64, f32, Size),
    Film(window::Id, u64, u64, f32, f32),
    Resize(window::Id, Size),
    Focused(window::Id),
    Key(window::Id, Key, Modifiers, bool),
    Modifiers(window::Id, Modifiers),
    Close(window::Id),
    Closed(window::Id),
    Watch(window::Id, Vec<PathBuf>),
    Palette(Palette),
    Desktop(crate::desktop::Desktop),
    NetworkReady(window::Id, u64, Result<NetworkChange, String>),
    Volumes(Vec<Volume>),
    VolumeReady(window::Id, VolumeId, Result<VolumeChange, String>),
    BackupReady(window::Id, Result<Vec<PathBuf>, String>),
    BackupHistory(window::Id, u64, Result<Vec<backup::Version>, String>),
    BackupChecked(window::Id, u64, Result<Vec<PathBuf>, String>),
    BackupRestored(window::Id, u64, Result<Vec<backup::RestoreResult>, String>),
    TrashSnapshot(
        window::Id,
        u64,
        Result<Vec<operations::TrashSnapshotItem>, String>,
    ),
    Begin(Request),
    Opened(window::Id, Result<Entry, String>, OpenTarget),
    RequestReady(Vec<(Place, Option<PathBuf>)>, bool, Inspection),
    JobProgress(u64, operations::Progress),
    JobDone(u64, Outcome),
    Pointer(window::Id, crate::pointer::PointerEvent),
    Admin(window::Id, u64, crate::admin::Event),
    Feedback(Option<window::Id>, Result<(), String>),
    /// Applications du poste relues (MLG-564).
    Apps(Arc<crate::apps::Catalog>),
    Drop(window::Id, PathBuf),
    /// Réponse du bureau hyprdesk à des éléments lâchés hors de la fenêtre
    /// (MLG-515).
    DesktopDrop(
        window::Id,
        Vec<PathBuf>,
        hyprdesk_files::transfer::Keys,
        Result<Option<hyprdesk_files::bridge::DeskTarget>, String>,
    ),
    /// Propositions de la barre d'adresse pour une saisie (MLG-518).
    PathCompletions(window::Id, String, Vec<String>),
    /// Icônes de fichiers trouvées (relevé du bureau, nom, image).
    IconsResolved(u64, Vec<(String, Option<iced::widget::image::Handle>)>),
    /// Le presse-papiers système porte des fichiers (`None` : injoignable).
    ClipboardFiles(Option<bool>),
    /// Fichiers lus du presse-papiers pour « Coller » (MLG-510).
    Pasted(
        window::Id,
        Result<Option<hyprdesk_files::clipboard::Files>, String>,
    ),
    TagsLoaded(
        window::Id,
        u64,
        Result<std::collections::HashSet<String>, String>,
    ),
    /// Connexion Wayland d'une fenêtre ouverte, pour ses glissés vers les
    /// autres applications et les fichiers qu'on y lâche (MLG-561, MLG-562).
    WlDragReady(window::Id, Option<hyprdesk_dnd::Handles>),
    /// Glisser-déposer Wayland : fin d'un glissé parti d'ici, ou fichiers
    /// reçus.
    Dnd(hyprdesk_dnd::Event),
    Noop,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OpenTarget {
    Current,
    Tab,
    Window,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Inspection {
    None,
    Preview,
    Properties,
}

#[derive(Debug, Clone)]
pub enum NetworkChange {
    Mounted(network::Connected),
    Unmounted(String),
    Forgotten(String),
    SmbShares {
        address: String,
        shares: Vec<String>,
    },
}

struct NetworkJob {
    id: u64,
    cancel: Option<tokio::sync::oneshot::Sender<()>>,
}

type Revision = Arc<tokio::sync::Mutex<u64>>;

pub struct App {
    pub roots: Roots,
    pub settings: Settings,
    pub lang: Lang,
    pub browsers: HashMap<window::Id, Browser>,
    pub looks: HashMap<window::Id, Look>,
    pub user_dirs: Vec<(String, PathBuf)>,
    pub volumes: Vec<PathBuf>,
    pub disks: Vec<Volume>,
    pub volume_jobs: HashSet<VolumeId>,
    pub backup_available: bool,
    pub backup_busy: bool,
    pub backup_sources: Vec<PathBuf>,
    pub palette: Option<Palette>,
    pub desktop: crate::desktop::Desktop,
    /// Applications du poste et préférences par type, pour « Ouvrir avec »
    /// (MLG-564) ; relues à chaque fenêtre et à « Ouvrir avec… ».
    pub apps: Arc<crate::apps::Catalog>,
    pub mounts: Vec<Mount>,
    pub network_ready: Vec<Protocol>,
    network_job: Option<NetworkJob>,
    tour_offer: bool,
    pub design: crate::theme::Design,
    theme: Theme,
    pub thumbnails: Thumbnails,
    pub jobs: VecDeque<Job>,
    /// Copie interne de Couper/Copier : ne sert que si le presse-papiers
    /// système est injoignable (MLG-510).
    pub clipboard: Option<Clipboard>,
    /// Le presse-papiers système porte des fichiers ; `None` : on ne sait
    /// pas (injoignable, pas encore relevé).
    pub clipboard_files: Option<bool>,
    /// Fichiers coupés en train d'être collés : à leur dépôt, le
    /// presse-papiers est vidé (ils ont changé de place).
    pending_cut: Option<Vec<PathBuf>>,
    /// Le bureau hyprdesk affiche l'icône d'un glissé sorti de la fenêtre
    /// (MLG-515).
    desk_ghost: bool,
    /// Fenêtres autour du glissé sorti de la fenêtre, relevées à sa sortie
    /// (`Some(None)` : inconnues).
    drag_layout: Option<Option<crate::hyprland::DragLayout>>,
    /// Glissé Wayland en cours : fenêtre, éléments et touches, pour retomber
    /// sur le pont du bureau si personne ne le prend.
    wl_drag: Option<(window::Id, Vec<PathBuf>, hyprdesk_files::transfer::Keys)>,
    pub undo: Vec<Vec<Undo>>,
    pub next_id: u64,
    pub active_job: Option<u64>,
    io: Arc<tokio::sync::Semaphore>,
    decode: Arc<tokio::sync::Semaphore>,
    settings_revision: Revision,
    session_revision: Revision,
    settings_valid: bool,
    startup_error: Option<String>,
    server: Option<Arc<ipc::Server>>,
    focused: Option<window::Id>,
}

const START_SIZE: Size = Size::new(1140., 725.);

impl App {
    pub fn boot(
        roots: Roots,
        request: Request,
        server: Option<Arc<ipc::Server>>,
    ) -> (Self, Task<Message>) {
        let (settings, startup_error) = Settings::load(&roots).map_or_else(
            |error| (Settings::default(), Some(error)),
            |settings| (settings, None),
        );
        let palette = (settings.appearance == Appearance::Hyprdesk)
            .then(|| hyprdesk_theme_client::ThemeClient::new().palette().ok())
            .flatten();
        let desktop = crate::desktop::Desktop::initial();
        let design =
            crate::theme::Design::new(&settings, palette.as_ref(), desktop.preferences.as_ref());
        let theme = crate::theme::theme(design);
        let tour_offer =
            !settings.tour_seen && matches!(request, Request::Open { .. } | Request::Restore);
        let mut app = Self {
            mounts: Vec::new(),
            network_ready: Vec::new(),
            network_job: None,
            tour_offer,
            design,
            theme,
            user_dirs: roots.user_dirs(),
            volumes: fs::mounts(),
            disks: Vec::new(),
            volume_jobs: HashSet::new(),
            backup_available: crate::backup::available(),
            backup_busy: false,
            backup_sources: Vec::new(),
            lang: Lang::new(
                settings
                    .language
                    .as_deref()
                    .or_else(|| desktop.preferences.as_ref().map(|d| d.language.as_str())),
            )
            .share(),
            desktop,
            apps: Arc::default(),
            roots,
            settings,
            browsers: HashMap::new(),
            looks: HashMap::new(),
            palette,
            thumbnails: Thumbnails::default(),
            jobs: VecDeque::new(),
            clipboard: None,
            clipboard_files: None,
            pending_cut: None,
            desk_ghost: false,
            drag_layout: None,
            wl_drag: None,
            undo: vec![],
            next_id: 1,
            active_job: None,
            io: Arc::new(tokio::sync::Semaphore::new(4)),
            decode: Arc::new(tokio::sync::Semaphore::new(2)),
            settings_revision: Revision::default(),
            session_revision: Revision::default(),
            settings_valid: startup_error.is_none(),
            startup_error,
            server,
            focused: None,
        };
        if matches!(request, Request::Restore) && app.settings.restore_session {
            let previous = config::read::<Vec<SavedWindow>>(&app.roots.state.join("session.json"));
            match previous {
                Ok(Some(previous)) if !previous.is_empty() => {
                    let tasks = previous
                        .into_iter()
                        .take(12)
                        .filter(|win| !win.tabs.is_empty())
                        .map(|win| {
                            let tabs: Vec<_> = win
                                .tabs
                                .into_iter()
                                .take(48)
                                .map(|saved| {
                                    let (root, mode) = saved.into_path();
                                    let root = if root.is_absolute() {
                                        root
                                    } else {
                                        app.roots.home.clone()
                                    };
                                    app.new_tab(Place::Local(root), mode)
                                })
                                .collect();
                            let active = win.active.min(tabs.len() - 1);
                            app.new_browser(tabs, active)
                        })
                        .collect::<Vec<_>>();
                    if !tasks.is_empty() {
                        return (app, Task::batch(tasks));
                    }
                }
                Err(error) => app.startup_error = Some(error),
                _ => {}
            }
        }
        (app, Task::done(Message::Begin(request)))
    }

    fn id(&mut self) -> u64 {
        let value = self.next_id;
        self.next_id += 1;
        value
    }

    fn new_tab(&mut self, place: Place, mode: Mode) -> Tab {
        Tab::new(self.id(), place, mode)
    }

    fn new_browser(&mut self, tabs: Vec<Tab>, active: usize) -> Task<Message> {
        let (id, open) = window::open(window_settings(START_SIZE, crate::desktop::APP_ID));
        let mut browser = Browser::new(Pane::new(tabs, active), START_SIZE);
        browser.status = self.startup_error.take();
        if std::mem::take(&mut self.tour_offer) && browser.status.is_none() {
            browser.dialog = Some(Dialog::Tour(0));
        }
        let index = browser.tab().slots.len() - 1;
        let load = self.load(id, browser.tab_mut(), index);
        self.browsers.insert(id, browser);
        // Dès l'ouverture : le pointeur Wayland de HyprFiles doit avoir vu
        // l'appui qui lancera un glissé (MLG-561).
        let ready = open.then(|id| {
            window::run(id, |w| hyprdesk_dnd::handles(w))
                .map(move |handles| Message::WlDragReady(id, handles))
        });
        Task::batch([ready, load, self.load_apps()])
    }

    /// Relit les applications du poste hors du fil de l'interface.
    fn load_apps(&self) -> Task<Message> {
        let locales = crate::apps::locales(self.lang.french());
        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || crate::apps::Catalog::load(&locales))
                    .await
                    .unwrap_or_default()
            },
            |catalog| Message::Apps(Arc::new(catalog)),
        )
    }

    /// Lance `app` sur ces chemins (MLG-564) ; une application en terminal
    /// passe par le terminal choisi.
    fn launch_app(
        &self,
        id: window::Id,
        app: &crate::apps::DesktopApp,
        paths: &[PathBuf],
    ) -> Task<Message> {
        let tasks = crate::apps::commands(app, paths)
            .into_iter()
            .filter_map(|mut argv| {
                if app.terminal {
                    let (program, mut args) = self.terminal_command();
                    if program != "xdg-terminal-exec" {
                        args.push("-e".into());
                    }
                    args.append(&mut argv);
                    argv = std::iter::once(program).chain(args).collect();
                }
                let mut argv = argv.into_iter();
                let program = argv.next()?;
                Some(external(id, program, argv.collect(), None))
            })
            .collect::<Vec<_>>();
        Task::batch(tasks)
    }

    /// Le terminal choisi (réglage de HyprFiles, puis du bureau), sinon
    /// `xdg-terminal-exec`.
    fn terminal_command(&self) -> (std::ffi::OsString, Vec<std::ffi::OsString>) {
        let terminal = if !self.settings.terminal.is_empty() {
            self.settings.terminal.as_slice()
        } else {
            self.desktop
                .preferences
                .as_ref()
                .map_or(&[] as &[String], |d| d.terminal.as_slice())
        };
        terminal.split_first().map_or_else(
            || ("xdg-terminal-exec".into(), Vec::new()),
            |(program, args)| (program.into(), args.iter().map(Into::into).collect()),
        )
    }

    pub fn title(&self, id: window::Id) -> String {
        if self.looks.contains_key(&id) {
            self.lang.get("Quick Look").to_owned()
        } else if let Some(browser) = self.browsers.get(&id) {
            format!(
                "{} · {}",
                location_label(browser.tab().place(), &self.roots.home, self.lang),
                self.settings.name
            )
        } else {
            self.settings.name.clone()
        }
    }

    pub fn theme(&self, _id: window::Id) -> Theme {
        self.theme.clone()
    }

    pub fn view(&self, id: window::Id) -> Element<'_, Message> {
        crate::ui::view(self, id)
    }

    pub fn subscription(&self) -> Subscription<Message> {
        let mut values = vec![
            event::listen_with(events),
            Subscription::run(udisks::subscription),
        ];
        if let Some(server) = &self.server {
            values.push(Subscription::run_with(server.clone(), ipc::subscription));
        }
        if self.settings.appearance == Appearance::Hyprdesk {
            values.push(Subscription::run(watch::palette));
        }
        if let Some(data) = self.roots.data.parent() {
            values.push(Subscription::run_with(
                (
                    hyprdesk_theme_client::desktop::published_path(),
                    hyprdesk_theme_client::desktop::smartui_apps(data),
                ),
                crate::desktop::watch,
            ));
        }
        if self.settings.file_manager_dbus {
            values.push(Subscription::run(crate::dbus::subscription));
        }
        values.push(Subscription::run(hyprdesk_dnd::events).map(Message::Dnd));
        for (id, browser) in &self.browsers {
            let mut paths = browser
                .panes
                .iter()
                .flat_map(|p| &p.tab().slots)
                .filter_map(|slot| match &slot.place {
                    Place::Local(path) => Some(path.clone()),
                    _ => None,
                })
                .collect::<Vec<_>>();
            paths.sort();
            paths.dedup();
            if !paths.is_empty() {
                values.push(Subscription::run_with((*id, paths), watch::directories));
            }
            // Les lectures en cours : une par onglet qui en a une.
            for tab in browser.panes.iter().flat_map(|p| &p.tabs) {
                if let Some(player) = tab.player.as_ref().filter(|p| !p.stopped) {
                    values.push(Subscription::run_with(
                        player.request.clone(),
                        crate::player::stream,
                    ));
                }
            }
        }
        Subscription::batch(values)
    }

    fn load(&mut self, id: window::Id, tab: &mut Tab, index: usize) -> Task<Message> {
        let slot = &mut tab.slots[index];
        if let Some(old) = slot.cancel.take() {
            old.store(true, Ordering::Relaxed);
        }
        let generation = self.id();
        let cancel = Cancel::default();
        slot.generation = generation;
        slot.cancel = Some(cancel.clone());
        slot.error = None;
        let place = slot.place.clone();
        let (tab, sort, descending, hidden) =
            (tab.id, tab.sort, tab.descending, self.settings.show_hidden);
        let pool = self.io.clone();
        let index_enabled = self.settings.plugins.index;
        let index_socket = std::env::var_os("HYPRDESK_INDEX_SOCK")
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
            .or_else(|| {
                self.desktop
                    .preferences
                    .as_ref()
                    .and_then(|desktop| desktop.index_socket.clone())
            });
        let tags = matches!(
            place,
            Place::Search {
                backend: SearchBackend::Direct,
                ..
            }
        )
        .then(|| fs::TagSearch {
            db: self.roots.data.join("tags.sqlite"),
            tags: self.settings.tags.clone(),
        });
        Task::perform(
            async move {
                let _permit = pool.acquire().await.map_err(|e| e.to_string())?;
                let indexed = if let Place::Search {
                    root,
                    query,
                    backend: SearchBackend::Indexed,
                } = &place
                {
                    if !index_enabled {
                        return Err("Index plugin disabled / Plugin d’index désactivé".into());
                    }
                    if crate::fs::cancelled(&cancel).is_err() {
                        return Err("Cancelled".into());
                    }
                    let root = tokio::fs::canonicalize(root)
                        .await
                        .map_err(|error| error.to_string())?;
                    Some(plugins::query_index(query, index_socket.as_deref(), &root).await?)
                } else {
                    None
                };
                tokio::task::spawn_blocking(move || {
                    if let (Some(answer), Place::Search { root, .. }) = (indexed, &place) {
                        fs::filter_index(answer, root, hidden, sort, descending, &cancel)
                    } else {
                        fs::list(&place, hidden, sort, descending, &cancel, tags.as_ref())
                    }
                })
                .await
                .map_err(|e| e.to_string())?
            },
            move |result| Message::Loaded(id, tab, index, generation, result),
        )
    }

    fn update_preview(
        &mut self,
        id: window::Id,
        browser: &mut Browser,
        force: bool,
    ) -> Task<Message> {
        let enabled = force
            || self.settings.inspector
            || browser.quicklook.is_some()
            || matches!(browser.dialog, Some(Dialog::Properties))
            || browser.tab().mode == Mode::Gallery
            || browser.tab().mode == Mode::Columns;
        let tab = browser.tab_mut();
        if !enabled || tab.slot().selected.len() != 1 || tab.slot().current().is_none() {
            tab.clear_previews();
            return Task::none();
        }
        let entry = tab.slot().current().unwrap().clone();
        let occupancy = self.update_occupancy(id, tab, &entry, false);
        if tab
            .preview
            .as_ref()
            .is_some_and(|(path, _)| *path == entry.path)
        {
            return occupancy;
        }
        if let Some(cancel) = tab.preview_cancel.take() {
            cancel.store(true, Ordering::Relaxed);
        }
        let generation = self.id();
        tab.preview_generation = generation;
        tab.preview = None;
        tab.player = None;
        let cancel = Cancel::default();
        tab.preview_cancel = Some(cancel.clone());
        let pool = self.decode.clone();
        let path = entry.path.clone();
        let tab_id = tab.id;
        let page = tab.preview_page;
        let hex = self.settings.preview_hex;
        // Le délai du Coup d'œil : une conversion qui le passe est abandonnée
        // (LibreOffice ou ffmpeg tués), la raison dite.
        let limit = preview::step(&entry).délai();
        let preview = Task::perform(
            async move {
                let _permit = pool.acquire().await.map_err(|e| e.to_string())?;
                let flag = cancel.clone();
                let work = tokio::task::spawn_blocking(move || {
                    preview::load_page(&entry, 1600, page, hex, &cancel)
                });
                match tokio::time::timeout(limit, work).await {
                    Ok(result) => result.map_err(|e| e.to_string())?,
                    Err(_) => {
                        flag.store(true, Ordering::Relaxed);
                        Err("Preview took too long / Aperçu trop long à produire".into())
                    }
                }
            },
            move |result| Message::Previewed(id, tab_id, generation, path.clone(), result),
        );
        Task::batch([preview, occupancy])
    }

    /// Lit le son ou la vidéo de l'aperçu, ou bascule lecture et pause ; au
    /// bout, reprend au début. Une lecture arrêtée (erreur) est relancée.
    fn play(&mut self, id: window::Id, browser: &mut Browser) {
        let number = self.id();
        let tab = browser.tab_mut();
        let Some(path) = tab
            .preview
            .as_ref()
            .filter(|(_, p)| matches!(p, Ok(Preview::Media { .. })))
            .map(|(path, _)| path.clone())
        else {
            return;
        };
        match &tab.player {
            Some(player) if !player.stopped && player.request.path == path => {
                player.send(hyprdesk_preview::media_player::Commande::Bascule);
            }
            _ => {
                tab.player = Some(crate::player::Player::new(crate::player::Request {
                    window: id,
                    tab: tab.id,
                    number,
                    path,
                }));
            }
        }
    }

    /// L'occupation d'un dossier choisi, demandée à hyprdesk (cache commun
    /// au Coup d'œil et au dialogue de fichiers, sinon calcul) ; abandonnée
    /// dès qu'une autre ligne est choisie. `refresh` : « Rafraîchir ».
    fn update_occupancy(
        &mut self,
        id: window::Id,
        tab: &mut Tab,
        entry: &Entry,
        refresh: bool,
    ) -> Task<Message> {
        if !entry.is_dir() || entry.link {
            tab.clear_occupancy();
            return Task::none();
        }
        let same = tab.occupancy.as_ref().is_some_and(|o| o.path == entry.path);
        if same && !refresh {
            return Task::none();
        }
        if same && tab.occupancy.as_ref().is_some_and(|o| o.busy) {
            return Task::none();
        }
        if let Some(cancel) = tab.occupancy_cancel.take() {
            cancel.store(true, Ordering::Relaxed);
        }
        let previous = tab.occupancy.take().filter(|_| same).and_then(|o| o.result);
        let generation = self.id();
        tab.occupancy_generation = generation;
        tab.occupancy = Some(crate::browser::Occupied {
            path: entry.path.clone(),
            result: previous,
            busy: true,
        });
        let cancel = Cancel::default();
        tab.occupancy_cancel = Some(cancel.clone());
        let path = entry.path.clone();
        let tab_id = tab.id;
        Task::perform(
            {
                let path = path.clone();
                async move {
                    tokio::task::spawn_blocking(move || {
                        crate::occupancy::load(&path, refresh, &cancel)
                    })
                    .await
                    .unwrap_or(Err(crate::occupancy::Failure::Cancelled))
                }
            },
            move |result| Message::Occupied(id, tab_id, generation, path.clone(), result),
        )
    }

    fn update_thumbnails(&mut self, id: window::Id, tab: &mut Tab) -> Task<Message> {
        let mode = tab.mode;
        let slot = tab.slot();
        let range = match mode {
            Mode::Icons => {
                let width = slot.scroll.width.max(1.);
                let columns = grid_columns(width, self.settings.icon_size);
                grid_entries(
                    slot.entries.len(),
                    columns,
                    grid_pitch(self.settings.icon_size, self.design.typography.body_size),
                    slot.scroll.offset,
                    slot.scroll.height.max(300.),
                )
            }
            Mode::Gallery => visible(
                slot.entries.len(),
                FILM_PITCH,
                tab.film_scroll.offset,
                tab.film_scroll.width.max(360.),
            ),
            _ => 0..0,
        };
        if range == tab.thumbnail_range {
            return Task::none();
        }
        let edge = thumb_edge(mode, self.settings.icon_size);
        let queue: Vec<_> = slot.entries[range.clone()]
            .iter()
            .filter(|entry| entry.kind == Kind::Image && !entry.link)
            .filter_map(|entry| {
                let key = preview::Key::new(entry, edge);
                self.thumbnails.needs(&key).then(|| (key, entry.clone()))
            })
            .take(100)
            .collect();
        tab.thumbnail_range = range;
        if let Some(cancel) = tab.thumbnail_cancel.take() {
            cancel.store(true, Ordering::Relaxed);
        }
        let generation = self.id();
        tab.thumbnail_generation = generation;
        if queue.is_empty() {
            return Task::none();
        }
        let cancel = Cancel::default();
        tab.thumbnail_cancel = Some(cancel.clone());
        let tab_id = tab.id;
        let pool = self.decode.clone();
        let (send, receive) = tokio::sync::mpsc::channel(8);
        let worker = Task::future(async move {
            for (key, entry) in queue {
                if cancel.load(Ordering::Relaxed) {
                    break;
                }
                let Ok(permit) = pool.clone().acquire_owned().await else {
                    break;
                };
                let flag = cancel.clone();
                let handle = tokio::task::spawn_blocking(move || {
                    let _permit = permit;
                    if let Ok(Preview::Image { handle, .. }) = preview::load(&entry, edge, &flag) {
                        Some(handle)
                    } else {
                        None
                    }
                })
                .await
                .ok()
                .flatten();
                if cancel.load(Ordering::Relaxed) || send.send((key, handle)).await.is_err() {
                    break;
                }
            }
            Message::Noop
        });
        let receive = iced::futures::stream::unfold(receive, move |mut receive| async move {
            let mut batch = Vec::with_capacity(8);
            batch.push(receive.recv().await?);
            while let Ok(item) = receive.try_recv() {
                batch.push(item);
            }
            Some((Message::Thumbnails(id, tab_id, generation, batch), receive))
        });
        Task::batch([worker, Task::stream(receive)])
    }

    pub fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Begin(request) => return self.begin(request),
            Message::RequestReady(entries, windows, inspection) => {
                let quicklook = inspection == Inspection::Preview;
                let properties = inspection == Inspection::Properties;
                let mut tabs: Vec<_> = entries
                    .into_iter()
                    .map(|(place, reveal)| {
                        let mut tab = self.new_tab(place, self.settings.default_mode);
                        tab.reveal = reveal;
                        tab
                    })
                    .collect();
                if tabs.is_empty() {
                    tabs.push(self.new_tab(
                        Place::Local(self.roots.home.clone()),
                        self.settings.default_mode,
                    ));
                }
                if !windows && let Some(id) = self.request_window() {
                    return self.with_browser(id, |app, browser| {
                        let index = browser.pane().tabs.len();
                        browser.pane_mut().tabs.append(&mut tabs);
                        let switch = app.switch_tab(id, browser, index);
                        if properties {
                            browser.dialog = Some(Dialog::Properties);
                        }
                        let look = if quicklook && browser.quicklook.is_none() {
                            app.quicklook(id, browser)
                        } else if let Some(look) = browser.quicklook.filter(|_| quicklook) {
                            window::gain_focus(look)
                        } else {
                            Task::none()
                        };
                        Task::batch([window::gain_focus(id), switch, look])
                    });
                }
                let task = if windows {
                    Task::batch(
                        tabs.into_iter()
                            .map(|tab| self.new_browser(vec![tab], 0))
                            .collect::<Vec<_>>(),
                    )
                } else {
                    self.new_browser(tabs, 0)
                };
                if (quicklook || properties)
                    && let Some(id) = self.target_window()
                {
                    return Task::batch([
                        task,
                        self.with_browser(id, |app, browser| {
                            if quicklook {
                                app.quicklook(id, browser)
                            } else {
                                browser.dialog = Some(Dialog::Properties);
                                Task::none()
                            }
                        }),
                    ]);
                }
                return task;
            }
            Message::Act(id, action) => {
                if self.looks.contains_key(&id) {
                    return self.look_action(id, action);
                }
                return self.with_browser(id, |app, browser| app.action(id, browser, action));
            }
            Message::Loaded(id, tab_id, index, generation, result) => {
                return self.with_browser(id, |app, browser| {
                    let active = browser.is_active(tab_id);
                    let Some(tab) = browser.find(tab_id) else {
                        return Task::none();
                    };
                    let Some(slot) = tab
                        .slots
                        .get_mut(index)
                        .filter(|slot| slot.generation == generation)
                    else {
                        return Task::none();
                    };
                    slot.cancel = None;
                    let cursor = slot.current().map(|item| item.path.clone());
                    let reveal = tab.reveal.take();
                    let mut icons = Task::none();
                    match result {
                        Ok(listing) => {
                            slot.entries = listing.entries;
                            icons = app.want_entry_icons(&slot.entries);
                            slot.partial = listing.partial;
                            if !slot.selected.is_empty() {
                                let paths: std::collections::HashSet<_> =
                                    slot.entries.iter().map(|item| &item.path).collect();
                                slot.selected.retain(|p| paths.contains(p));
                            }
                            slot.cursor = reveal
                                .as_ref()
                                .or(cursor.as_ref())
                                .and_then(|p| slot.entries.iter().position(|item| &item.path == p));
                            if reveal.is_some()
                                && let Some(cursor) = slot.cursor
                            {
                                slot.select(cursor, false, false);
                            } else if tab.mode == Mode::Gallery
                                && slot.selected.is_empty()
                                && !slot.entries.is_empty()
                            {
                                slot.select(0, false, false);
                            }
                            slot.anchor = slot.cursor;
                        }
                        Err(error) => {
                            slot.error = Some(error);
                        }
                    }
                    tab.thumbnail_range = 0..0;
                    if !active {
                        return icons;
                    }
                    let scroll = if reveal.is_some() {
                        app.reveal_cursor(tab, index)
                    } else {
                        let slot = &tab.slots[index];
                        scroll_vertical(
                            scroll_id(tab.id, index, slot.generation),
                            slot.scroll.offset,
                        )
                    };
                    let thumbs = app.update_thumbnails(id, tab);
                    Task::batch([
                        scroll,
                        thumbs,
                        icons,
                        app.update_preview(id, browser, false),
                    ])
                });
            }
            Message::Player(id, tab_id, number, event) => {
                if let Some(player) = self
                    .browsers
                    .get_mut(&id)
                    .and_then(|b| b.find(tab_id))
                    .and_then(|tab| tab.player.as_mut())
                    .filter(|player| player.request.number == number)
                {
                    player.apply(event);
                }
            }
            Message::Previewed(id, tab_id, generation, path, result) => {
                if let Some(tab) = self.browsers.get_mut(&id).and_then(|b| b.find(tab_id))
                    && tab.preview_generation == generation
                    && tab.preview_cancel.is_some()
                {
                    tab.preview_cancel = None;
                    tab.preview = Some((path, result));
                }
            }
            Message::Occupied(id, tab_id, generation, path, result) => {
                if let Some(tab) = self.browsers.get_mut(&id).and_then(|b| b.find(tab_id))
                    && tab.occupancy_generation == generation
                    && let Some(state) = tab.occupancy.as_mut()
                    && state.path == path
                {
                    tab.occupancy_cancel = None;
                    state.busy = false;
                    if result != Err(crate::occupancy::Failure::Cancelled) {
                        state.result = Some(result);
                    }
                }
            }
            Message::Thumbnails(id, tab, generation, values) => {
                if self
                    .browsers
                    .get_mut(&id)
                    .and_then(|b| b.find(tab))
                    .is_some_and(|tab| tab.thumbnail_generation == generation)
                {
                    for (key, handle) in values {
                        self.thumbnails.insert(key, handle);
                    }
                }
            }
            Message::Scroll(id, tab, slot, generation, offset, size) => {
                return self.with_browser(id, |app, browser| {
                    let Some(tab) = browser.find(tab) else {
                        return Task::none();
                    };
                    let Some(slot) = tab
                        .slots
                        .get_mut(slot)
                        .filter(|slot| slot.generation == generation)
                    else {
                        return Task::none();
                    };
                    slot.scroll = Viewport {
                        offset,
                        width: size.width,
                        height: size.height,
                    };
                    app.update_thumbnails(id, tab)
                });
            }
            Message::Film(id, tab, generation, offset, width) => {
                return self.with_browser(id, |app, browser| {
                    let Some(tab) = browser.find(tab) else {
                        return Task::none();
                    };
                    if tab.slot().generation != generation {
                        return Task::none();
                    }
                    tab.film_scroll = Viewport {
                        offset,
                        width,
                        height: 0.,
                    };
                    app.update_thumbnails(id, tab)
                });
            }
            Message::Focused(id) => {
                if self.browsers.contains_key(&id) {
                    self.focused = Some(id);
                    // Des fichiers ont pu être copiés ailleurs (bureau,
                    // autre gestionnaire) : « Coller » suit le presse-papiers.
                    return Task::perform(
                        async {
                            tokio::task::spawn_blocking(hyprdesk_files::clipboard::offers_files)
                                .await
                                .ok()
                                .flatten()
                        },
                        Message::ClipboardFiles,
                    );
                }
            }
            Message::ClipboardFiles(files) => self.clipboard_files = files,
            Message::PathCompletions(id, value, completions) => {
                if let Some(browser) = self.browsers.get_mut(&id)
                    && browser.path_input.as_deref() == Some(value.as_str())
                {
                    browser.path_completions = completions;
                    browser.path_pick = None;
                }
            }
            Message::IconsResolved(generation, found) => {
                self.desktop.resolved(generation, found);
            }
            Message::DesktopDrop(id, paths, keys, result) => {
                use hyprdesk_files::bridge::DeskTarget;
                return match result {
                    Ok(Some(DeskTarget::Folder(destination))) => self
                        .with_browser(id, |app, browser| {
                            app.drop_into(browser, paths, destination, keys)
                        }),
                    Ok(Some(DeskTarget::Trash)) => self.enqueue(Operation::Trash(paths)),
                    // Le bureau s'en est chargé, ou n'était pas sous le
                    // pointeur ; sans hyprdesk, un glissé hors de la fenêtre
                    // ne mène nulle part.
                    Ok(Some(DeskTarget::Taken)) | Ok(None) | Err(_) => Task::none(),
                };
            }
            Message::Pasted(id, result) => {
                let files = match result {
                    Ok(files) => files,
                    // Presse-papiers injoignable : la copie interne.
                    Err(_) => self
                        .clipboard
                        .as_ref()
                        .map(|c| hyprdesk_files::clipboard::Files {
                            paths: c.paths.clone(),
                            cut: c.cut,
                        }),
                };
                let Some(files) = files else {
                    self.clipboard_files = Some(false);
                    return Task::none();
                };
                return self.with_browser(id, |app, browser| {
                    let Some(destination) = local_destination(browser) else {
                        return app.unavailable_destination(browser);
                    };
                    app.pending_cut = files.cut.then(|| files.paths.clone());
                    browser.dialog = Some(Dialog::Transfer {
                        sources: files.paths,
                        destination,
                        cut: files.cut,
                    });
                    Task::none()
                });
            }
            Message::Resize(id, size) => {
                if let Some(browser) = self.browsers.get_mut(&id) {
                    browser.size = size;
                }
            }
            Message::Modifiers(id, modifiers) => {
                if let Some(browser) = self.browsers.get_mut(&id) {
                    browser.modifiers = modifiers;
                }
            }
            Message::Key(id, key, modifiers, captured) => {
                return self.key(id, key, modifiers, captured);
            }
            Message::Close(id) => return self.close(id),
            Message::Closed(id) => {
                self.browsers.remove(&id);
                hyprdesk_dnd::unregister(id);
                if let Some(look) = self.looks.remove(&id)
                    && let Some(browser) = self.browsers.get_mut(&look.browser)
                {
                    browser.quicklook = None;
                }
                if self.browsers.is_empty() && self.looks.is_empty() {
                    return iced::exit();
                }
            }
            Message::Watch(id, paths) => {
                return self.with_browser(id, |app, browser| {
                    let mut tasks = Vec::new();
                    for pane in &mut browser.panes {
                        let tab = pane.tab_mut();
                        for index in 0..tab.slots.len() {
                            let slot = &tab.slots[index];
                            if let Place::Local(path) = &slot.place
                                && paths.contains(path)
                            {
                                if tab.active == index {
                                    tab.clear_previews();
                                }
                                tasks.push(app.load(id, tab, index));
                            }
                        }
                    }
                    Task::batch(tasks)
                });
            }
            Message::Palette(palette) => {
                if self.palette.as_ref() != Some(&palette) {
                    self.palette = Some(palette);
                    self.refresh_theme();
                }
            }
            Message::Desktop(desktop) => {
                if self.desktop.preferences != desktop.preferences {
                    self.lang = Lang::new(
                        self.settings
                            .language
                            .as_deref()
                            .or_else(|| desktop.preferences.as_ref().map(|d| d.language.as_str())),
                    )
                    .share();
                    self.desktop = desktop;
                    self.refresh_theme();
                } else {
                    self.desktop = desktop;
                }
                // Nouveau relevé (thème, design) : les icônes des dossiers
                // ouverts sont recherchées à nouveau.
                let entries: Vec<crate::model::Entry> = self
                    .browsers
                    .values()
                    .flat_map(|b| b.panes.iter())
                    .flat_map(|pane| pane.tabs.iter())
                    .flat_map(|tab| tab.slots.iter())
                    .flat_map(|slot| slot.entries.iter().cloned())
                    .collect();
                return self.want_entry_icons(&entries);
            }
            Message::Opened(id, result, target) => {
                return self.with_browser(id, |app, browser| match result {
                    Ok(entry) => app.open_entry(id, browser, entry, target),
                    Err(error) => {
                        browser.status = Some(error);
                        Task::none()
                    }
                });
            }
            Message::JobProgress(id, progress) => {
                if let Some(job) = self.jobs.iter_mut().find(|job| job.id == id) {
                    job.progress = progress;
                }
            }
            Message::NetworkReady(id, job, result) => {
                if self
                    .network_job
                    .as_ref()
                    .is_none_or(|current| current.id != job)
                {
                    return Task::none();
                }
                self.network_job = None;
                match result {
                    Ok(NetworkChange::SmbShares { address, shares }) => {
                        if let Some(browser) = self.browsers.get_mut(&id)
                            && let Some(Dialog::Connect(form)) = &mut browser.dialog
                            && form.protocol == Protocol::Smb
                            && form.address == address
                        {
                            form.shares = Some(shares);
                        }
                    }
                    Ok(NetworkChange::Mounted(connection)) => {
                        let save = if let Some(profile) = connection.profile {
                            self.settings.plugins.remember(profile);
                            self.save_settings(id)
                        } else {
                            Task::none()
                        };
                        let mount = connection.mount;
                        let path = mount.path.clone();
                        self.mounts
                            .retain(|item| item.server.uri != mount.server.uri);
                        self.mounts.push(mount);
                        self.volumes = fs::mounts();
                        let navigate = self.with_browser(id, |app, browser| {
                            if matches!(browser.dialog, Some(Dialog::Connect(_))) {
                                browser.dialog = Some(Dialog::Plugins);
                            }
                            if let Some(path) = path {
                                browser.dialog = None;
                                let task = app.navigate(id, browser, Place::Local(path), true);
                                if connection.keyring_failed {
                                    browser.status = Some(app.lang.get("Connection saved; the keyring could not save the password.").into());
                                }
                                return task;
                            }
                            browser.status =
                                Some(app.lang.get("Mounted, local path unavailable").into());
                            Task::none()
                        });
                        return Task::batch([save, navigate]);
                    }
                    Ok(NetworkChange::Unmounted(uri)) => {
                        self.mounts.retain(|mount| mount.server.uri != uri);
                        self.volumes = fs::mounts();
                        return self.with_browser(id, |app, browser| app.refresh(id, browser));
                    }
                    Ok(NetworkChange::Forgotten(uri)) => {
                        self.settings
                            .plugins
                            .connections
                            .retain(|saved| saved.uri != uri);
                        return self.save_settings(id);
                    }
                    Err(error) => {
                        if let Some(browser) = self.browsers.get_mut(&id) {
                            browser.status = Some(error);
                        }
                    }
                }
            }
            Message::Volumes(volumes) => {
                self.disks = volumes;
                self.volumes = fs::mounts();
            }
            Message::VolumeReady(id, volume, result) => {
                self.volume_jobs.remove(&volume);
                self.volumes = fs::mounts();
                if let Ok(change) = &result
                    && let Some(entry) = self.disks.iter_mut().find(|entry| entry.id == volume)
                {
                    match change {
                        VolumeChange::Open(path) if !entry.mount_points.contains(path) => {
                            entry.mount_points.push(path.clone());
                        }
                        VolumeChange::Unmounted(_) => entry.mount_points.clear(),
                        VolumeChange::Open(_) => {}
                    }
                }
                return self.with_browser(id, |app, browser| match result {
                    Ok(VolumeChange::Open(path)) => {
                        app.navigate(id, browser, Place::Local(path), true)
                    }
                    Ok(VolumeChange::Unmounted(paths)) => {
                        browser.status = None;
                        if browser
                            .tab()
                            .place()
                            .root()
                            .is_some_and(|path| paths.iter().any(|mount| path.starts_with(mount)))
                        {
                            return app.navigate(
                                id,
                                browser,
                                Place::Local(app.roots.home.clone()),
                                false,
                            );
                        }
                        Task::none()
                    }
                    Err(error) => {
                        browser.status = Some(error);
                        Task::none()
                    }
                });
            }
            Message::BackupReady(id, result) => {
                self.backup_busy = false;
                match result {
                    Ok(sources) => self.backup_sources = sources,
                    Err(error) => {
                        if let Some(browser) = self.browsers.get_mut(&id) {
                            browser.status = Some(error);
                        }
                    }
                }
            }
            Message::BackupHistory(id, request, result) => {
                if let Some(timeline) = self.backup_timeline(id, request) {
                    timeline.busy = None;
                    match result {
                        Ok(versions) => timeline.versions = versions,
                        Err(error) => timeline.error = Some(error),
                    }
                }
            }
            Message::BackupChecked(id, request, result) => {
                if let Some(timeline) = self.backup_timeline(id, request) {
                    timeline.busy = None;
                    match result {
                        Ok(found) => timeline.found = Some(found),
                        Err(error) => timeline.error = Some(error),
                    }
                }
            }
            Message::BackupRestored(id, request, result) => {
                if let Some(timeline) = self.backup_timeline(id, request) {
                    timeline.busy = None;
                    match result {
                        Ok(results) => timeline.results = Some(results),
                        Err(error) => timeline.error = Some(error),
                    }
                    return self.with_browser(id, |app, browser| app.refresh(id, browser));
                }
            }
            Message::TrashSnapshot(id, request, result) => {
                return self.with_browser(id, |app, browser| {
                    let Some(Dialog::EmptyTrash {
                        request: current,
                        items,
                    }) = &mut browser.dialog
                    else {
                        return Task::none();
                    };
                    if *current != request {
                        return Task::none();
                    }
                    match result {
                        Ok(snapshot) if snapshot.is_empty() => {
                            browser.dialog = None;
                            browser.status = Some(app.lang.get("The Trash is empty").into());
                            return app.refresh(id, browser);
                        }
                        Ok(snapshot) => *items = Some(snapshot),
                        Err(error) => {
                            browser.dialog = None;
                            browser.status = Some(error);
                        }
                    }
                    Task::none()
                });
            }
            Message::JobDone(id, mut outcome) => {
                let mut error = outcome.errors.first().cloned();
                if !outcome.undo.is_empty() {
                    self.undo.push(std::mem::take(&mut outcome.undo));
                    if self.undo.len() > 32 {
                        self.undo.remove(0);
                    }
                }
                let mut retry = None;
                let mut focus = Task::none();
                if let Some(job) = self.jobs.iter_mut().find(|job| job.id == id) {
                    retry = crate::admin::Retry::after(&job.operation, &outcome);
                    job.outcome = Some(outcome);
                }
                self.active_job = None;
                // Accès refusé : proposer la reprise en administrateur dans la
                // fenêtre active, au lieu de s'arrêter sur l'erreur.
                if let Some(retry) = retry
                    && let Some(window) = self.target_window()
                    && let Some(browser) = self.browsers.get_mut(&window)
                {
                    browser.dialog = Some(Dialog::Admin(Admin {
                        retry,
                        password: Default::default(),
                        error: None,
                        busy: false,
                    }));
                    error = None;
                    focus = focus_input(input_id(window, "admin"));
                }
                let ids: Vec<_> = self.browsers.keys().copied().collect();
                let tasks = ids
                    .into_iter()
                    .map(|id| {
                        self.with_browser(id, |app, browser| {
                            browser.status = error.clone();
                            app.refresh(id, browser)
                        })
                    })
                    .collect::<Vec<_>>();
                return Task::batch(tasks.into_iter().chain([self.start_job(), focus]));
            }
            Message::Pointer(id, event) => {
                use crate::pointer::PointerEvent;
                let Some(browser) = self.browsers.get_mut(&id) else {
                    return Task::none();
                };
                match event {
                    PointerEvent::RightPress(at) => browser.pointer = at,
                    // L'élément appuyé, s'il y en a un, prépare son glissé
                    // juste après (Action::Entry).
                    PointerEvent::LeftPress(at) => {
                        browser.press = at;
                        browser.drag = None;
                        if let Some(arrange) = &mut browser.arrange {
                            arrange.grab = None;
                        }
                        self.drag_layout = None;
                        self.wl_drag = None;
                        if std::mem::take(&mut self.desk_ghost) {
                            hyprdesk_files::bridge::show_ghost(&[]);
                        }
                    }
                    PointerEvent::Move(at) => {
                        if let Some(grab) = browser
                            .arrange
                            .as_mut()
                            .and_then(|arrange| arrange.grab.as_mut())
                        {
                            grab.at = at;
                            grab.active |= grab.origin.distance(at) >= Drag::THRESHOLD;
                        }
                        if let Some(drag) = &mut browser.drag {
                            drag.at = at;
                            drag.active |= drag.origin.distance(at) >= Drag::THRESHOLD;
                            // Hors de la fenêtre, l'icône est dessinée par le
                            // bureau, au-dessus de tout (MLG-515).
                            let out = drag.active && outside(browser.size, at);
                            if out != self.desk_ghost {
                                self.desk_ghost = out;
                                hyprdesk_files::bridge::show_ghost(if out {
                                    &drag.paths
                                } else {
                                    &[]
                                });
                            }
                            if !out {
                                self.drag_layout = None;
                            }
                        }
                        // Sorti au-dessus d'une autre application : un vrai
                        // glissé Wayland, qu'elle peut prendre (MLG-561).
                        // Au-dessus du bureau, le glissé reste interne.
                        if let Some(drag) = browser.drag.as_ref()
                            && drag.active
                            && outside(browser.size, at)
                            && self.wl_drag.is_none()
                        {
                            let layout = self
                                .drag_layout
                                .get_or_insert_with(crate::hyprland::drag_layout);
                            if layout.as_ref().is_none_or(|l| l.over_window(at))
                                && hyprdesk_dnd::start(id, &drag.paths)
                            {
                                self.wl_drag = Some((id, drag.paths.clone(), keys_of(browser)));
                                browser.drag = None;
                            }
                        }
                    }
                    // Après les cibles de dépôt : ce qui reste n'a pas été
                    // déposé. Un appui sans glissé réduit enfin la sélection.
                    PointerEvent::LeftRelease => {
                        // Bloc lâché hors de tout emplacement : il reste où
                        // il était.
                        if let Some(arrange) = &mut browser.arrange {
                            arrange.grab = None;
                        }
                        if std::mem::take(&mut self.desk_ghost) {
                            hyprdesk_files::bridge::show_ghost(&[]);
                        }
                        // Lâché hors de la fenêtre : peut-être sur le bureau
                        // hyprdesk, à qui l'on demande ce qui est sous le
                        // pointeur (MLG-515).
                        self.drag_layout = None;
                        if let Some(drag) = browser.drag.as_ref()
                            && drag.active
                            && outside(browser.size, drag.at)
                        {
                            let paths = drag.paths.clone();
                            let keys = keys_of(browser);
                            browser.drag = None;
                            return ask_desktop(id, paths, keys);
                        }
                        if let Some(drag) = browser.drag.take()
                            && !drag.active
                            && let Some((tab, slot, index)) = drag.collapse
                            && let Some(view) =
                                browser.find(tab).and_then(|tab| tab.slots.get_mut(slot))
                            && index < view.entries.len()
                        {
                            view.select(index, false, false);
                        }
                    }
                }
            }
            Message::Admin(id, job_id, event) => {
                let result = match event {
                    crate::admin::Event::Progress(progress) => {
                        if let Some(job) = self.jobs.iter_mut().find(|job| job.id == job_id) {
                            job.progress = progress;
                        }
                        // Premier avancement : sudo a accepté, le dialogue se
                        // ferme et la barre prend le relais.
                        if let Some(browser) = self.browsers.get_mut(&id)
                            && matches!(&browser.dialog, Some(Dialog::Admin(admin)) if admin.busy)
                        {
                            browser.dialog = None;
                        }
                        return Task::none();
                    }
                    crate::admin::Event::Done(result) => result,
                };
                let outcome = match result {
                    Ok(outcome) => outcome,
                    Err(failure) => {
                        self.jobs.retain(|job| job.id != job_id);
                        let error = match failure {
                            crate::admin::Failure::Password => {
                                self.lang.get("Incorrect password").to_owned()
                            }
                            crate::admin::Failure::Other(error) => error,
                        };
                        let Some(browser) = self.browsers.get_mut(&id) else {
                            return Task::none();
                        };
                        if let Some(Dialog::Admin(admin)) = &mut browser.dialog {
                            admin.busy = false;
                            admin.error = Some(error);
                            return focus_input(input_id(id, "admin"));
                        }
                        browser.status = Some(error);
                        return Task::none();
                    }
                };
                let error = outcome.errors.first().cloned();
                if let Some(job) = self.jobs.iter_mut().find(|job| job.id == job_id) {
                    job.outcome = Some(outcome);
                }
                if let Some(browser) = self.browsers.get_mut(&id)
                    && matches!(browser.dialog, Some(Dialog::Admin(_)))
                {
                    browser.dialog = None;
                }
                let ids: Vec<_> = self.browsers.keys().copied().collect();
                return Task::batch(ids.into_iter().map(|window| {
                    self.with_browser(window, |app, browser| {
                        if window == id {
                            browser.status = error.clone();
                        }
                        app.refresh(window, browser)
                    })
                }));
            }
            Message::Apps(catalog) => self.apps = catalog,
            Message::Feedback(id, Err(error)) => {
                let target = id
                    .filter(|id| self.browsers.contains_key(id))
                    .or_else(|| self.browsers.keys().next().copied());
                let browser = target.and_then(|id| self.browsers.get_mut(&id));
                if let Some(browser) = browser {
                    browser.status = Some(error);
                }
            }
            Message::Drop(id, path) => {
                return self.with_browser(id, |_, browser| {
                    let Some(destination) = local_destination(browser) else {
                        return Task::none();
                    };
                    if let Some(Dialog::Transfer {
                        sources,
                        destination: current,
                        cut: false,
                    }) = &mut browser.dialog
                        && destination == *current
                    {
                        if !sources.contains(&path) {
                            sources.push(path);
                        }
                    } else {
                        browser.dialog = Some(Dialog::Transfer {
                            sources: vec![path],
                            destination,
                            cut: false,
                        });
                    }
                    Task::none()
                });
            }
            Message::TagsLoaded(id, tab, values) => {
                if let Some(browser) = self.browsers.get_mut(&id)
                    && browser.tab().id == tab
                    && let Some(Dialog::Tags { common, .. }) = &mut browser.dialog
                {
                    match values {
                        Ok(values) => *common = Some(values),
                        Err(error) => {
                            browser.status = Some(error);
                            *common = Some(Default::default());
                        }
                    }
                }
            }
            Message::WlDragReady(id, handles) => {
                if let Some(handles) = handles {
                    hyprdesk_dnd::register(id, handles);
                }
            }
            // Fichiers lâchés sur une fenêtre par une autre application (ou
            // une autre fenêtre de HyprFiles) : comme un dépôt X11, vers le
            // dossier affiché (MLG-562).
            Message::Dnd(hyprdesk_dnd::Event::Received { window, paths, .. }) => {
                return Task::batch(
                    paths
                        .into_iter()
                        .map(|path| Task::done(Message::Drop(window, path))),
                );
            }
            Message::Dnd(outcome) => {
                if std::mem::take(&mut self.desk_ghost) {
                    hyprdesk_files::bridge::show_ghost(&[]);
                }
                match outcome {
                    hyprdesk_dnd::Event::Received { .. } => {}
                    hyprdesk_dnd::Event::Dropped(id) => {
                        if self.wl_drag.as_ref().is_some_and(|(from, ..)| *from == id) {
                            self.wl_drag = None;
                        }
                    }
                    // Personne n'en a voulu : peut-être lâché sur le bureau,
                    // qui ne parle que le pont (MLG-515).
                    hyprdesk_dnd::Event::Refused(id) => {
                        if let Some((from, paths, keys)) = self.wl_drag.take()
                            && from == id
                        {
                            return ask_desktop(id, paths, keys);
                        }
                    }
                }
            }
            Message::Feedback(_, Ok(())) | Message::Noop => {}
        }
        Task::none()
    }

    fn begin(&mut self, request: Request) -> Task<Message> {
        // Icônes lâchées depuis le bureau hyprdesk sur une fenêtre (MLG-515) :
        // la fenêtre de ce titre, sinon la dernière active ; dans le dossier
        // affiché, avec la règle d'un dépôt interne.
        if let Request::Drop {
            paths,
            window,
            keys,
        } = request
        {
            let target = window
                .as_deref()
                .and_then(|title| {
                    self.browsers
                        .keys()
                        .copied()
                        .find(|&id| self.title(id) == title)
                })
                .or_else(|| self.target_window());
            let Some(id) = target else {
                return Task::none();
            };
            let dropped = self.with_browser(id, |app, browser| {
                let Some(destination) = local_destination(browser) else {
                    return app.unavailable_destination(browser);
                };
                app.drop_into(browser, paths, destination, keys)
            });
            return Task::batch([dropped, window::gain_focus(id)]);
        }
        if matches!(
            request,
            Request::Restore | Request::Settings | Request::Plugins
        ) && let Some(id) = self.request_window()
        {
            let panel =
                match request {
                    Request::Settings => self
                        .with_browser(id, |app, browser| app.action(id, browser, Action::Settings)),
                    Request::Plugins => self
                        .with_browser(id, |app, browser| app.action(id, browser, Action::Plugins)),
                    _ => Task::none(),
                };
            return Task::batch([panel, window::gain_focus(id)]);
        }
        let (place, dialog) = match request {
            Request::Restore => (Place::Local(self.roots.home.clone()), None),
            Request::Settings => (
                Place::Local(self.roots.home.clone()),
                Some(Dialog::Settings),
            ),
            Request::Plugins => {
                self.network_ready = Protocol::ALL
                    .into_iter()
                    .filter(|protocol| network::available(*protocol))
                    .collect();
                (Place::Local(self.roots.home.clone()), Some(Dialog::Plugins))
            }
            Request::Trash => (Place::Trash, None),
            Request::Search(query, root) => (self.search_place(root, &query), None),
            Request::Open { paths, windows } => {
                return self.resolve_request(paths, windows, false, Inspection::None);
            }
            Request::Reveal(path) => {
                return self.resolve_request(vec![path], false, true, Inspection::None);
            }
            Request::RevealItems { paths, properties } => {
                return self.resolve_request(
                    paths,
                    false,
                    true,
                    if properties {
                        Inspection::Properties
                    } else {
                        Inspection::None
                    },
                );
            }
            Request::Preview(path) => {
                return self.resolve_request(vec![path], false, true, Inspection::Preview);
            }
            Request::Drop { .. } => return Task::none(),
        };
        if let Some(id) = self.request_window() {
            return self.with_browser(id, |app, browser| {
                Task::batch([
                    window::gain_focus(id),
                    app.push_tab(id, browser, place, app.settings.default_mode),
                ])
            });
        }
        let tab = self.new_tab(place, self.settings.default_mode);
        let id = tab.id;
        let task = self.new_browser(vec![tab], 0);
        if let Some(browser) = self.browsers.values_mut().find(|b| b.tab().id == id) {
            if dialog.is_some() {
                browser.dialog = dialog;
            }
            browser.search_input =
                search_input(browser.tab().place(), self.settings.plugins.search);
        }
        task
    }

    fn resolve_request(
        &self,
        paths: Vec<PathBuf>,
        windows: bool,
        reveal: bool,
        inspection: Inspection,
    ) -> Task<Message> {
        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || {
                    paths
                        .into_iter()
                        .take(48)
                        .map(|path| {
                            if (path.is_dir() && !reveal) || path.parent().is_none() {
                                (Place::Local(path), None)
                            } else {
                                let parent = path.parent().unwrap().to_owned();
                                (Place::Local(parent), Some(path))
                            }
                        })
                        .collect::<Vec<_>>()
                })
                .await
                .unwrap_or_default()
            },
            move |result| Message::RequestReady(result, windows, inspection),
        )
    }

    /// Fenêtre qui reçoit une demande venue d'ailleurs (relance, ouverture
    /// depuis le bureau) : une fenêtre de l'espace affiché, la plus
    /// récemment active ; aucune → `None`, une nouvelle fenêtre s'ouvre là.
    /// Hors de Hyprland, la dernière fenêtre active comme avant.
    fn request_window(&self) -> Option<window::Id> {
        let Some(titles) = crate::hyprland::titles_here() else {
            return self.target_window();
        };
        let mut recent: Vec<window::Id> = self.browsers.keys().copied().collect();
        recent.sort_unstable_by(|a, b| b.cmp(a));
        self.focused
            .into_iter()
            .chain(recent)
            .filter(|id| self.browsers.contains_key(id))
            .find(|&id| titles.contains(&self.title(id)))
    }

    fn target_window(&self) -> Option<window::Id> {
        self.focused
            .filter(|id| self.browsers.contains_key(id))
            .or_else(|| self.browsers.keys().copied().max())
    }

    /// « Coller » a de quoi coller : des fichiers dans le presse-papiers
    /// système, ou la copie interne s'il est injoignable.
    pub fn can_paste(&self) -> bool {
        self.clipboard_files.unwrap_or(self.clipboard.is_some())
    }

    fn with_browser(
        &mut self,
        id: window::Id,
        f: impl FnOnce(&mut Self, &mut Browser) -> Task<Message>,
    ) -> Task<Message> {
        let Some(mut browser) = self.browsers.remove(&id) else {
            return Task::none();
        };
        let task = f(self, &mut browser);
        self.browsers.insert(id, browser);
        task
    }

    fn close(&mut self, id: window::Id) -> Task<Message> {
        if self.looks.contains_key(&id) {
            return window::close(id);
        }
        let Some(browser) = self.browsers.get(&id) else {
            return Task::none();
        };
        if matches!(&browser.dialog, Some(Dialog::TimeMachine(timeline)) if timeline.busy == Some(Work::Restore))
        {
            return Task::none();
        }
        if self.browsers.len() == 1 && self.network_busy() {
            if let Some(browser) = self.browsers.get_mut(&id) {
                browser.status = Some(
                    self.lang
                        .get("Wait for the current operation or cancel it before closing")
                        .into(),
                );
            }
            return Task::none();
        }
        if self.browsers.len() == 1 && self.active_job.is_some() {
            if let Some(browser) = self.browsers.get_mut(&id) {
                browser.status = Some(
                    self.lang
                        .get("Wait for the current operation or cancel it before closing")
                        .into(),
                );
                browser.dialog = Some(Dialog::Jobs);
            }
            return Task::none();
        }
        let look = self.browsers.get(&id).and_then(|browser| browser.quicklook);
        let close = Task::batch(std::iter::once(window::close(id)).chain(look.map(window::close)));
        let only = (self.browsers.len() == 1).then_some(id);
        self.save_session(only).chain(close)
    }

    fn save_session(&mut self, skip: Option<window::Id>) -> Task<Message> {
        if !self.settings.restore_session {
            return Task::none();
        }
        let mut values: Vec<_> = self
            .browsers
            .iter()
            .filter(|(id, _)| Some(**id) != skip || self.browsers.len() == 1)
            .map(|(id, browser)| (*id, browser.saved(&self.roots.home)))
            .collect();
        values.sort_by_key(|(id, _)| *id);
        let windows = values
            .into_iter()
            .map(|(_, window)| window)
            .collect::<Vec<_>>();
        let sequence = self.id();
        persist(
            self.roots.state.join("session.json"),
            windows,
            sequence,
            self.session_revision.clone(),
            None,
        )
    }

    fn refresh_theme(&mut self) {
        self.design = crate::theme::Design::new(
            &self.settings,
            self.palette.as_ref(),
            self.desktop.preferences.as_ref(),
        );
        self.theme = crate::theme::theme(self.design);
    }

    fn save_settings(&mut self, id: window::Id) -> Task<Message> {
        if !self.settings_valid {
            return Task::none();
        }
        let sequence = self.id();
        persist(
            self.roots.settings(),
            self.settings.clone(),
            sequence,
            self.settings_revision.clone(),
            Some(id),
        )
    }

    fn refresh(&mut self, id: window::Id, browser: &mut Browser) -> Task<Message> {
        let mut tasks = Vec::new();
        for pane in &mut browser.panes {
            let tab = pane.tab_mut();
            tab.clear_previews();
            for index in 0..tab.slots.len() {
                tasks.push(self.load(id, tab, index));
            }
        }
        Task::batch(tasks)
    }

    fn navigate(
        &mut self,
        id: window::Id,
        browser: &mut Browser,
        place: Place,
        record: bool,
    ) -> Task<Message> {
        browser.path_input = None;
        browser.status = None;
        browser.search_input = search_input(&place, self.settings.plugins.search);
        let tab = browser.tab_mut();
        tab.navigate(place, record);
        self.load(id, tab, 0)
    }

    fn switch_tab(&mut self, id: window::Id, browser: &mut Browser, index: usize) -> Task<Message> {
        let pane = browser.pane_mut();
        if index >= pane.tabs.len() {
            return Task::none();
        }
        pane.active = index;
        browser.path_input = None;
        browser.status = None;
        browser.search_input = search_input(browser.tab().place(), self.settings.plugins.search);
        self.activate(id, browser)
    }

    fn activate(&mut self, id: window::Id, browser: &mut Browser) -> Task<Message> {
        let tab = browser.tab_mut();
        let tasks = tab
            .slots
            .iter()
            .enumerate()
            .flat_map(|(index, slot)| {
                [scroll_vertical(
                    scroll_id(tab.id, index, slot.generation),
                    slot.scroll.offset,
                )]
            })
            .collect::<Vec<_>>();
        let pending = (0..tab.slots.len())
            .filter(|index| tab.slots[*index].generation == 0)
            .collect::<Vec<_>>();
        let loads = pending
            .into_iter()
            .map(|index| self.load(id, tab, index))
            .collect::<Vec<_>>();
        tab.thumbnail_range = 0..0;
        let thumbs = self.update_thumbnails(id, tab);
        Task::batch(
            tasks
                .into_iter()
                .chain(loads)
                .chain([thumbs, self.update_preview(id, browser, false)]),
        )
    }

    fn push_tab(
        &mut self,
        id: window::Id,
        browser: &mut Browser,
        place: Place,
        mode: Mode,
    ) -> Task<Message> {
        let tab = self.new_tab(place, mode);
        let index = browser.pane().tabs.len();
        browser.pane_mut().tabs.push(tab);
        self.switch_tab(id, browser, index)
    }

    fn remove_tab(&mut self, id: window::Id, browser: &mut Browser, index: usize) -> Task<Message> {
        let pane = browser.pane_mut();
        if index >= pane.tabs.len() {
            return Task::none();
        }
        if pane.tabs.len() == 1 {
            if browser.panes.len() == 2 {
                browser.panes.remove(browser.active);
                browser.active = 0;
                return self.activate(id, browser);
            }
            return Task::done(Message::Close(id));
        }
        let tab = pane.tabs.remove(index);
        pane.closed.push((tab.place().clone(), tab.mode));
        if pane.closed.len() > 24 {
            pane.closed.remove(0);
        }
        let active = if index < pane.active {
            pane.active - 1
        } else {
            pane.active.min(pane.tabs.len() - 1)
        };
        self.switch_tab(id, browser, active)
    }

    fn open_entry(
        &mut self,
        id: window::Id,
        browser: &mut Browser,
        entry: Entry,
        target: OpenTarget,
    ) -> Task<Message> {
        if entry.trash.is_some() {
            return self.quicklook(id, browser);
        }
        if entry.is_dir() {
            let place = Place::Local(entry.path);
            match target {
                OpenTarget::Current => self.navigate(id, browser, place, true),
                OpenTarget::Tab => self.push_tab(id, browser, place, browser.tab().mode),
                OpenTarget::Window => {
                    let tab = self.new_tab(place, browser.tab().mode);
                    self.new_browser(vec![tab], 0)
                }
            }
        } else if entry.kind == Kind::Special {
            self.quicklook(id, browser)
        } else {
            // L'application par défaut d'après le type que donne le nom
            // (shared-mime-info), comme « Ouvrir avec » : `xdg-open` hors
            // bureau connu lit le contenu par `file`, et un .blend compressé
            // y devient application/zstd, confié au gestionnaire d'archives.
            // Catalogue pas encore lu ou type sans application : `xdg-open`.
            let apps = self.apps.clone();
            match default_app(&apps, &entry.path) {
                Some(app) => self.launch_app(id, app, &[entry.path]),
                None => external(
                    id,
                    "xdg-open".into(),
                    vec![entry.path.into_os_string()],
                    None,
                ),
            }
        }
    }

    fn select_entry(
        &mut self,
        id: window::Id,
        browser: &mut Browser,
        tab_id: u64,
        slot: usize,
        index: usize,
        intent: (bool, bool),
    ) -> Task<Message> {
        let (open, menu) = intent;
        if let Some(pane) = browser
            .panes
            .iter()
            .position(|pane| pane.tab().id == tab_id)
        {
            browser.active = pane;
        }
        let modifiers = browser.modifiers;
        let press = browser.press;
        let tab = browser.tab_mut();
        if tab.id != tab_id
            || !tab
                .slots
                .get(slot)
                .is_some_and(|slot| index < slot.entries.len())
        {
            return Task::none();
        }
        if tab.active != slot || tab.slot().cursor != Some(index) {
            tab.preview_page = 1;
        }
        tab.active = slot;
        let already = tab
            .slot()
            .selected
            .contains(&tab.slot().entries[index].path);
        let plain = !open && !menu && !modifiers.shift() && !modifiers.control();
        // Appui simple sur un élément d'une sélection multiple : on la garde
        // pour la glisser ; relâché sans glisser, elle se réduit à lui.
        let keep = hyprdesk_files::selection::keeps_for_drag(
            &tab.slot().selected,
            &tab.slot().entries[index].path,
            plain,
        );
        if !keep && (!menu || !already) {
            tab.slot_mut().select(
                index,
                modifiers.shift() && !open && !menu,
                modifiers.control() && !open && !menu,
            );
        }
        let pressed = &tab.slot().entries[index].path;
        let drag = (!open
            && !menu
            && !matches!(tab.slot().place, Place::Trash)
            && tab.slot().selected.contains(pressed))
        .then(|| Drag {
            paths: tab
                .slot()
                .entries
                .iter()
                .filter(|entry| tab.slot().selected.contains(&entry.path))
                .map(|entry| entry.path.clone())
                .collect(),
            origin: press,
            at: press,
            active: false,
            collapse: keep.then_some((tab_id, slot, index)),
            target: None,
        });
        let entry = tab.slot().entries[index].clone();
        let columns = tab.mode == Mode::Columns && matches!(tab.slot().place, Place::Local(_));
        if !menu && open && (!columns || !entry.is_dir()) {
            return self.open_entry(id, browser, entry, OpenTarget::Current);
        }
        let mut task = Task::none();
        if columns && !menu && !modifiers.shift() && !modifiers.control() {
            let next = entry.is_dir().then_some(Place::Local(entry.path));
            if tab.slots.get(slot + 1).map(|s| &s.place) != next.as_ref()
                || tab.slots.len() > slot + 2
            {
                let previous = tab.place().clone();
                tab.slots.truncate(slot + 1);
                if let Some(next) = next {
                    tab.slots.push(Slot::new(next));
                    task = self
                        .load(id, tab, slot + 1)
                        .chain(operation::snap_to::<Message>(
                            column_scroll_id(tab.id),
                            operation::RelativeOffset {
                                x: Some(1.),
                                y: None,
                            },
                        ));
                }
                if &previous != tab.place() {
                    tab.back.push(previous);
                    if tab.back.len() > 128 {
                        tab.back.remove(0);
                    }
                    tab.forward.clear();
                }
            }
        }
        browser.drag = drag;
        if menu {
            browser.dialog = Some(Dialog::Context {
                at: browser.pointer,
                menu: Menu::Items,
            });
        }
        Task::batch([
            task,
            self.update_preview(id, browser, menu && self.settings.inspector),
        ])
    }

    fn reveal_cursor(&self, tab: &mut Tab, slot: usize) -> Task<Message> {
        let view = &mut tab.slots[slot];
        let Some(index) = view.cursor else {
            return Task::none();
        };
        if tab.mode == Mode::Gallery {
            let pitch = FILM_PITCH;
            let x = reveal_offset(tab.film_scroll.offset, tab.film_scroll.width, index, pitch);
            tab.film_scroll.offset = x;
            return operation::scroll_to(
                film_id(tab.id),
                AbsoluteOffset {
                    x: Some(x),
                    y: None,
                },
            );
        }
        let (row, pitch) = if tab.mode == Mode::Icons {
            (
                index / grid_columns(view.scroll.width, self.settings.icon_size),
                grid_pitch(self.settings.icon_size, self.design.typography.body_size),
            )
        } else {
            (index, list_pitch(self.design.typography.body_size))
        };
        let y = reveal_offset(view.scroll.offset, view.scroll.height, row, pitch);
        view.scroll.offset = y;
        scroll_vertical(scroll_id(tab.id, slot, view.generation), y)
    }

    fn action(&mut self, id: window::Id, browser: &mut Browser, action: Action) -> Task<Message> {
        if matches!(&browser.dialog, Some(Dialog::TimeMachine(timeline)) if timeline.busy == Some(Work::Restore))
        {
            return Task::none();
        }
        // Un menu contextuel se ferme dès qu'on y choisit quelque chose.
        if matches!(browser.dialog, Some(Dialog::Context { .. }))
            && !matches!(action, Action::Dismiss)
        {
            browser.dialog = None;
        }
        match action {
            Action::Navigate(route) => return self.navigate(id, browser, route.into(), true),
            Action::Back | Action::Forward => {
                let tab = browser.tab_mut();
                let reverse = matches!(action, Action::Back);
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
            Action::Parent => {
                let next = match browser.tab().place() {
                    Place::Local(path) => {
                        path.parent().map(|path| Place::Local(path.to_path_buf()))
                    }
                    Place::Search { root, .. } => Some(Place::Local(root.clone())),
                    Place::Trash => Some(Place::Local(self.roots.home.clone())),
                };
                if let Some(place) = next {
                    return self.navigate(id, browser, place, true);
                }
            }
            Action::Reload => {
                self.volumes = fs::mounts();
                return self.refresh(id, browser);
            }
            action @ (Action::OpenVolume(_) | Action::UnmountVolume(_)) => {
                let (volume, mount) = match action {
                    Action::OpenVolume(volume) => (volume, true),
                    Action::UnmountVolume(volume) => (volume, false),
                    _ => unreachable!(),
                };
                if !self.volume_jobs.insert(volume.clone()) {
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
            Action::Hidden => {
                self.settings.show_hidden = !self.settings.show_hidden;
                return Task::batch([self.refresh(id, browser), self.save_settings(id)]);
            }
            Action::NewTab => {
                return self.push_tab(
                    id,
                    browser,
                    Place::Local(self.roots.home.clone()),
                    self.settings.default_mode,
                );
            }
            Action::NewWindow => {
                let tab = self.new_tab(browser.tab().place().clone(), browser.tab().mode);
                return self.new_browser(vec![tab], 0);
            }
            Action::Tab(index) => return self.switch_tab(id, browser, index),
            Action::TabMenu(index) => {
                browser.dialog = Some(Dialog::Context {
                    at: browser.pointer,
                    menu: Menu::Tab(index),
                });
                return self.switch_tab(id, browser, index);
            }
            Action::CloseTab(index) => return self.remove_tab(id, browser, index),
            Action::ReopenTab => {
                if let Some((place, mode)) = browser.pane_mut().closed.pop() {
                    return self.push_tab(id, browser, place, mode);
                }
            }
            Action::DuplicateTab => {
                browser.dialog = None;
                return self.push_tab(
                    id,
                    browser,
                    browser.tab().place().clone(),
                    browser.tab().mode,
                );
            }
            Action::DetachTab => {
                browser.dialog = None;
                let index = browser.pane().active;
                if browser.pane().tabs.len() < 2 {
                    return Task::none();
                }
                let tab = browser.pane_mut().tabs.remove(index);
                let active = index.min(browser.pane().tabs.len() - 1);
                return Task::batch([
                    self.new_browser(vec![tab], 0),
                    self.switch_tab(id, browser, active),
                ]);
            }
            Action::Pane(index) => {
                if index < browser.panes.len() {
                    browser.active = index;
                    return self.switch_tab(id, browser, browser.pane().active);
                }
            }
            Action::Mode(mode) => {
                browser.dialog = None;
                let tab = browser.tab_mut();
                if tab.mode == mode {
                    return Task::none();
                }
                if tab.slots.len() > 1 {
                    let last = tab.slots.pop().unwrap();
                    tab.slots.clear();
                    tab.slots.push(last);
                    tab.active = 0;
                }
                tab.mode = mode;
                tab.slot_mut().scroll.offset = 0.;
                if mode == Mode::Gallery && tab.slot().selected.is_empty() {
                    tab.slot_mut().select(0, false, false);
                }
                tab.clear_previews();
                return self.activate(id, browser);
            }
            Action::Split => {
                browser.dialog = None;
                if browser.panes.len() == 2 {
                    browser.panes.remove(1 - browser.active);
                    browser.active = 0;
                } else {
                    let tab = self.new_tab(
                        Place::Local(browser.primary_path(&self.roots.home)),
                        browser.tab().mode,
                    );
                    browser.panes.push(Pane::new(vec![tab], 0));
                    let second = browser.panes[1].tab_mut();
                    return self.load(id, second, 0);
                }
            }
            Action::Sort(sort) => {
                let tab = browser.tab_mut();
                if tab.sort == sort {
                    tab.descending = !tab.descending;
                } else {
                    tab.sort = sort;
                    tab.descending = false;
                }
                browser.dialog = None;
                return self.refresh(id, browser);
            }
            Action::SelectAll => {
                let slot = browser.tab_mut().slot_mut();
                slot.selected = slot.entries.iter().map(|item| item.path.clone()).collect();
                slot.cursor = (!slot.entries.is_empty()).then_some(0);
                return self.update_preview(id, browser, false);
            }
            Action::ClearSelection => {
                let slot = browser.tab_mut().slot_mut();
                slot.selected.clear();
                slot.cursor = None;
                slot.anchor = None;
                return self.update_preview(id, browser, false);
            }
            Action::Entry {
                tab,
                slot,
                index,
                path,
                open,
                menu,
            } => {
                if browser
                    .find(tab)
                    .and_then(|tab| tab.slots.get(slot))
                    .and_then(|slot| slot.entries.get(index))
                    .is_some_and(|entry| entry.path == path)
                {
                    return self.select_entry(id, browser, tab, slot, index, (open, menu));
                }
            }
            Action::MoveCursor(delta, extend) => {
                return self.move_cursor(id, browser, delta, extend);
            }
            Action::OpenSelected | Action::OpenSelectedTab | Action::OpenSelectedWindow => {
                browser.dialog = None;
                if let Some(entry) = browser.tab().slot().current().cloned() {
                    let target = match action {
                        Action::OpenSelectedTab => OpenTarget::Tab,
                        Action::OpenSelectedWindow => OpenTarget::Window,
                        _ => OpenTarget::Current,
                    };
                    return self.open_entry(id, browser, entry, target);
                }
            }
            Action::EditPath => {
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
            Action::PathInput(value) => {
                browser.path_input = Some(value.clone());
                return self.path_completions(id, browser, value);
            }
            Action::PathComplete(index) => {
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
            Action::PathPick(delta) => {
                browser.path_pick =
                    crate::complete::step(browser.path_pick, browser.path_completions.len(), delta);
            }
            Action::SubmitPath => {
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
                            let task = self.action(id, browser, Action::Plugins);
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
            Action::FocusSearch => {
                browser.dialog = None;
                browser.show_search = true;
                return focus_input(input_id(id, "search"));
            }
            Action::SearchInput(value) => browser.search_input = value,
            Action::SubmitSearch => {
                let root = browser.primary_path(&self.roots.home);
                let place = self.search_place(root, &browser.search_input);
                return self.navigate(id, browser, place, true);
            }
            Action::SaveSearch => {
                if let Place::Search { query, .. } = browser.tab().place() {
                    browser.dialog = Some(Dialog::Text {
                        command: TextCommand::SaveSearch,
                        value: query.clone(),
                    });
                    return focus_input(input_id(id, "form"));
                }
            }
            Action::RemoveSearch(index) => {
                if index < self.settings.smart.len() {
                    self.settings.smart.remove(index);
                    return self.save_settings(id);
                }
            }
            Action::Sidebar => {
                self.settings.sidebar = !self.settings.sidebar;
                return self.save_settings(id);
            }
            Action::Inspector => {
                browser.dialog = None;
                self.settings.inspector = !self.settings.inspector;
                return Task::batch([
                    self.save_settings(id),
                    self.update_preview(id, browser, false),
                ]);
            }
            Action::Arrange(on) => {
                browser.dialog = None;
                browser.drag = None;
                browser.arrange = on.then(crate::layout::Arrange::default);
            }
            Action::ArrangeGrab(piece) => {
                if let Some(arrange) = &mut browser.arrange {
                    arrange.grab = Some(crate::layout::Grab {
                        piece,
                        origin: browser.press,
                        at: browser.press,
                        active: false,
                        target: None,
                    });
                }
            }
            Action::ArrangeHover(spot) => {
                if let Some(grab) = browser
                    .arrange
                    .as_mut()
                    .and_then(|arrange| arrange.grab.as_mut())
                    .filter(|grab| grab.piece.accepts(spot))
                {
                    grab.target = Some(spot);
                }
            }
            Action::ArrangeLeave(spot) => {
                if let Some(grab) = browser
                    .arrange
                    .as_mut()
                    .and_then(|arrange| arrange.grab.as_mut())
                    .filter(|grab| grab.target == Some(spot))
                {
                    grab.target = None;
                }
            }
            Action::ArrangeDrop(spot) => {
                let Some(grab) = browser
                    .arrange
                    .as_mut()
                    .and_then(|arrange| arrange.grab.take())
                else {
                    return Task::none();
                };
                if grab.active && self.settings.layout.place(grab.piece, spot) {
                    return self.save_settings(id);
                }
            }
            Action::ArrangeReset => {
                if self.settings.layout != crate::layout::Layout::default() {
                    self.settings.layout = crate::layout::Layout::default();
                    return self.save_settings(id);
                }
            }
            Action::Section(index) => {
                if let Some(section) = browser.sidebar_sections.get_mut(index) {
                    *section = !*section;
                }
            }
            Action::AddFavorite => {
                browser.dialog = None;
                let location = browser
                    .tab()
                    .slot()
                    .current()
                    .filter(|entry| entry.is_dir() && entry.trash.is_none())
                    .map(|entry| entry.path.clone())
                    .or_else(|| browser.tab().place().root().map(Path::to_path_buf));
                if let Some(location) = location {
                    let path = encode_path(&location);
                    if !self.settings.favorites.contains(&path) {
                        self.settings.favorites.push(path);
                        return self.save_settings(id);
                    }
                }
            }
            Action::RemoveFavorite(path) => {
                self.settings
                    .favorites
                    .retain(|favorite| *favorite != encode_path(&path));
                return self.save_settings(id);
            }
            Action::Actions => browser.dialog = Some(Dialog::Actions),
            Action::DropHover(path) => {
                if let Some(drag) = &mut browser.drag {
                    drag.target = Some(path);
                }
            }
            Action::DropLeave(path) => {
                if let Some(drag) = &mut browser.drag
                    && drag.target.as_ref() == Some(&path)
                {
                    drag.target = None;
                }
            }
            Action::DropOn(destination) => {
                if let Some(drag) = take_drag(browser) {
                    return self.drop_into(browser, drag.paths, destination, keys_of(browser));
                }
            }
            Action::DropOnPane(pane) => {
                if let Some(Place::Local(destination)) = browser
                    .panes
                    .get(pane)
                    .map(|pane| pane.tab().place().clone())
                    && let Some(drag) = take_drag(browser)
                {
                    return self.drop_into(browser, drag.paths, destination, keys_of(browser));
                }
            }
            Action::DropTrash => {
                if let Some(drag) = take_drag(browser) {
                    return self.enqueue(Operation::Trash(drag.paths));
                }
            }
            Action::BackgroundClick(tab) => {
                if let Some(pane) = browser.panes.iter().position(|pane| pane.tab().id == tab) {
                    browser.active = pane;
                }
                return self.action(id, browser, Action::ClearSelection);
            }
            Action::Lasso {
                tab,
                slot,
                area,
                done,
            } => {
                let Some(pane) = browser.panes.iter().position(|pane| pane.tab().id == tab) else {
                    return Task::none();
                };
                browser.active = pane;
                let add = browser.modifiers.control() || browser.modifiers.shift();
                let text_size = self.design.typography.body_size;
                let icon_size = self.settings.icon_size;
                let tab = browser.tab_mut();
                let layout = if tab.mode == Mode::Icons {
                    Layout::Grid {
                        icon_size,
                        text_size,
                    }
                } else {
                    Layout::List { text_size }
                };
                let Some(view) = tab.slots.get_mut(slot) else {
                    return Task::none();
                };
                let base = view
                    .lasso_base
                    .get_or_insert_with(|| {
                        if add {
                            view.selected.clone()
                        } else {
                            HashSet::new()
                        }
                    })
                    .clone();
                let hits = lasso_hits(layout, view.entries.len(), view.scroll.width, area);
                view.selected = hyprdesk_files::selection::lasso(
                    Some(&base),
                    hits.iter().map(|index| view.entries[*index].path.clone()),
                );
                view.cursor = hits.last().copied();
                view.anchor = hits.first().copied();
                tab.active = slot;
                if !done {
                    return Task::none();
                }
                tab.slots[slot].lasso_base = None;
                return self.update_preview(id, browser, false);
            }
            Action::BackgroundMenu(pane) => {
                if pane < browser.panes.len() {
                    browser.active = pane;
                }
                let task = self.action(id, browser, Action::ClearSelection);
                browser.dialog = Some(Dialog::Context {
                    at: browser.pointer,
                    menu: Menu::Folder,
                });
                return task;
            }
            Action::AdminPassword(password) => {
                if let Some(Dialog::Admin(admin)) = &mut browser.dialog
                    && !admin.busy
                {
                    admin.password = password;
                }
            }
            Action::SubmitAdmin => {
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
                let job = self.id();
                let cancel = Cancel::default();
                self.jobs.push_back(Job {
                    id: job,
                    total: operation.len(),
                    progress: operations::Progress::default(),
                    cancel: cancel.clone(),
                    outcome: None,
                    operation: operation.operation(),
                    privileged: true,
                });
                return Task::stream(crate::admin::run(operation, password, cancel))
                    .map(move |event| Message::Admin(id, job, event));
            }
            Action::Settings => browser.dialog = Some(Dialog::Settings),
            Action::Plugins => {
                self.network_ready = Protocol::ALL
                    .into_iter()
                    .filter(|protocol| network::available(*protocol))
                    .collect();
                browser.status = None;
                browser.dialog = Some(Dialog::Plugins);
            }
            Action::IndexEnabled(enabled) => {
                self.settings.plugins.index = enabled;
                return Task::batch([self.save_settings(id), self.refresh(id, browser)]);
            }
            Action::BackupEnabled(enabled) => {
                self.settings.plugins.backup = enabled;
                return self.save_settings(id);
            }
            Action::OpenBackup => {
                return self.backup_selection(id, browser, crate::backup::Request::List);
            }
            Action::AddToBackup => {
                let sources = selected_paths(browser);
                if !sources.is_empty() {
                    return self.backup_selection(
                        id,
                        browser,
                        crate::backup::Request::Add(sources),
                    );
                }
            }
            Action::TimeMachine => {
                let paths = selected_paths(browser);
                if self.settings.plugins.backup && self.backup_available && !paths.is_empty() {
                    let request = self.id();
                    browser.dialog = Some(Dialog::TimeMachine(backup::Timeline::new(
                        request,
                        paths.clone(),
                    )));
                    return Task::perform(backup::history(paths), move |result| {
                        Message::BackupHistory(id, request, result)
                    });
                }
            }
            Action::ChooseBackupDate(index) => {
                if let Some(Dialog::TimeMachine(timeline)) = &mut browser.dialog
                    && timeline.busy.is_none()
                    && let Some(version) = timeline.versions.get(index)
                {
                    let request = self.id();
                    timeline.request = request;
                    timeline.selected = Some(index);
                    timeline.found = None;
                    timeline.error = None;
                    timeline.results = None;
                    timeline.busy = Some(Work::Check);
                    return Task::perform(
                        backup::check(version.id.clone(), timeline.paths.clone()),
                        move |result| Message::BackupChecked(id, request, result),
                    );
                }
            }
            Action::RestoreBackupVersion => {
                if let Some(Dialog::TimeMachine(timeline)) = &mut browser.dialog
                    && timeline.can_restore()
                    && let Some(index) = timeline.selected
                    && let Some(paths) = &timeline.found
                {
                    let request = self.id();
                    timeline.request = request;
                    timeline.error = None;
                    timeline.busy = Some(Work::Restore);
                    return Task::perform(
                        backup::restore(timeline.versions[index].id.clone(), paths.clone()),
                        move |result| Message::BackupRestored(id, request, result),
                    );
                }
            }
            Action::RemoveFromBackup(path) => {
                return self.backup_selection(id, browser, crate::backup::Request::Remove(path));
            }
            Action::SearchBackend(backend) => {
                self.settings.plugins.search = backend;
                browser.search_input = search_input(browser.tab().place(), backend);
                return self.save_settings(id);
            }
            Action::NetworkEnabled(protocol, enabled) => {
                self.settings
                    .plugins
                    .network
                    .retain(|plugin| *plugin != protocol);
                if enabled {
                    self.settings.plugins.network.push(protocol);
                }
                return self.save_settings(id);
            }
            Action::Connect(protocol) => {
                if self.settings.plugins.network.contains(&protocol) {
                    browser.status = None;
                    browser.dialog = Some(Dialog::Connect(NetworkForm::new(protocol)));
                    return focus_input(input_id(id, "server"));
                }
            }
            Action::OpenSavedConnection(uri) => {
                if self.network_busy() {
                    return Task::none();
                }
                let plugins = &self.settings.plugins;
                let Some(profile) = plugins.connections.iter().find(|saved| saved.uri == uri)
                else {
                    return Task::none();
                };
                if !plugins.network.contains(&profile.protocol) {
                    browser.status = Some(
                        self.lang
                            .get("Enable the corresponding network plugin first")
                            .into(),
                    );
                    return Task::none();
                }
                if let Some(path) = self
                    .mounts
                    .iter()
                    .find(|mount| mount.server.uri == uri)
                    .and_then(|mount| mount.path.clone())
                {
                    browser.dialog = None;
                    return self.navigate(id, browser, Place::Local(path), true);
                }
                browser.dialog = Some(Dialog::Connect(NetworkForm::saved(profile.clone())));
                return self.action(id, browser, Action::SubmitConnection);
            }
            Action::ForgetConnection(uri) => {
                if self.network_busy() {
                    return Task::none();
                }
                let connections = &mut self.settings.plugins.connections;
                if connections
                    .iter()
                    .any(|saved| saved.uri == uri && saved.password_saved)
                {
                    browser.status = None;
                    let message = self.lang.get("The saved password could not be removed. Unlock the keyring and try again.").to_owned();
                    return self.network_task(id, async move {
                        crate::keyring::forget(&uri).await.map_err(|()| message)?;
                        Ok(NetworkChange::Forgotten(uri))
                    });
                }
                connections.retain(|saved| saved.uri != uri);
                return self.save_settings(id);
            }
            Action::RememberConnection(remember) => {
                if let Some(Dialog::Connect(form)) = &mut browser.dialog {
                    form.remember = remember;
                }
            }
            Action::ConnectAddress(value) => {
                if let Some(Dialog::Connect(form)) = &mut browser.dialog {
                    form.address = value;
                    form.shares = None;
                    form.use_keyring = false;
                    browser.status = None;
                }
            }
            Action::ConnectPassword(value) => {
                if let Some(Dialog::Connect(form)) = &mut browser.dialog {
                    form.credentials.password = value;
                    form.shares = None;
                }
            }
            Action::ConnectDomain(value) => {
                if let Some(Dialog::Connect(form)) = &mut browser.dialog {
                    form.credentials.domain = value;
                    form.shares = None;
                }
            }
            Action::ConnectGuest(value) => {
                if let Some(Dialog::Connect(form)) = &mut browser.dialog {
                    form.credentials.anonymous = value;
                    form.shares = None;
                    if value {
                        form.credentials.password = Default::default();
                    }
                }
            }
            action @ (Action::SubmitConnection | Action::ConnectShare(_)) => {
                let Some(Dialog::Connect(form)) = &mut browser.dialog else {
                    return Task::none();
                };
                if self.network_job.is_some()
                    || !self.settings.plugins.network.contains(&form.protocol)
                {
                    return Task::none();
                }
                if let Action::ConnectShare(share) = action {
                    let Some(uri) = form
                        .shares
                        .as_ref()
                        .filter(|shares| shares.contains(&share))
                        .and_then(|_| network::Server::parse(form.protocol, &form.address).ok())
                        .and_then(|server| server.smb_share_uri(&share))
                    else {
                        return Task::none();
                    };
                    form.address = uri;
                    form.shares = None;
                }
                match network::Server::parse(form.protocol, &form.address) {
                    Ok(server) if server.is_smb_root() => {
                        browser.status = None;
                        form.shares = None;
                        let credentials = form.credentials.clone();
                        let address = form.address.clone();
                        return self.network_task(id, async move {
                            network::list_smb_shares(&server, credentials)
                                .await
                                .map(|shares| NetworkChange::SmbShares { address, shares })
                        });
                    }
                    Ok(server) => {
                        browser.status = None;
                        let credentials = network::Credentials {
                            password: std::mem::take(&mut form.credentials.password),
                            ..form.credentials.clone()
                        };
                        let password_saved = self
                            .settings
                            .plugins
                            .connections
                            .iter()
                            .any(|saved| saved.uri == server.uri && saved.password_saved);
                        let remember = form.remember && self.settings_valid;
                        let use_keyring = std::mem::take(&mut form.use_keyring);
                        let keyring_error = self.lang
                            .get("The saved password is unavailable. Unlock the keyring or enter the password.")
                            .to_owned();
                        return self.network_task(id, async move {
                            network::connect(
                                server,
                                credentials,
                                remember,
                                password_saved,
                                use_keyring,
                                &keyring_error,
                            )
                            .await
                            .map(NetworkChange::Mounted)
                        });
                    }
                    Err(error) => browser.status = Some(error),
                }
            }
            Action::Disconnect(uri) => {
                if self.network_job.is_some() {
                    return Task::none();
                }
                let Some(mount) = self
                    .mounts
                    .iter()
                    .find(|mount| mount.server.uri == uri)
                    .cloned()
                else {
                    return Task::none();
                };
                browser.status = None;
                return self.network_task(id, async move {
                    network::unmount(&mount)
                        .await
                        .map(|()| NetworkChange::Unmounted(uri))
                });
            }
            Action::CancelConnection => {
                if let Some(cancel) = self.network_job.as_mut().and_then(|job| job.cancel.take()) {
                    let _ = cancel.send(());
                }
            }
            Action::Tour => browser.dialog = Some(Dialog::Tour(0)),
            Action::TourNext => {
                if let Some(Dialog::Tour(step)) = &mut browser.dialog {
                    if *step + 1 < crate::tour::STEPS.len() {
                        *step += 1;
                    } else {
                        return self.action(id, browser, Action::TourFinish);
                    }
                }
            }
            Action::TourBack => {
                if let Some(Dialog::Tour(step)) = &mut browser.dialog {
                    *step = step.saturating_sub(1);
                }
            }
            Action::TourFinish => {
                if matches!(browser.dialog, Some(Dialog::Tour(_))) {
                    browser.dialog = None;
                    self.settings.tour_seen = true;
                    return self.save_settings(id);
                }
            }

            Action::Jobs => browser.dialog = Some(Dialog::Jobs),
            Action::Palette => {
                browser.dialog = Some(Dialog::Palette(String::new()));
                return focus_input(input_id(id, "palette"));
            }
            Action::PaletteInput(value) => browser.dialog = Some(Dialog::Palette(value)),
            Action::PaletteSubmit => {
                let Some(Dialog::Palette(query)) = browser.dialog.take() else {
                    return Task::none();
                };
                if let Some((_, action)) = palette_actions(self.lang, &query).into_iter().next() {
                    return self.action(id, browser, action);
                }
            }
            Action::Properties => {
                browser.dialog = Some(Dialog::Properties);
                return self.update_preview(id, browser, true);
            }
            Action::Tags => {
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
            Action::TagInput(input) => {
                if let Some(Dialog::Tags { value, .. }) = &mut browser.dialog {
                    *value = input;
                }
            }
            Action::SaveTag => {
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
            Action::ToggleTag(tag) => {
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
            Action::RemoveTag(tag) => {
                self.settings.tags.retain(|item| item.id != tag);
                return self.save_settings(id);
            }
            Action::RenameTag(tag) => {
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
            Action::Appearance(value) => {
                self.settings.appearance = value;
                self.refresh_theme();
                return self.save_settings(id);
            }
            Action::DefaultMode(value) => {
                self.settings.default_mode = value;
                return self.save_settings(id);
            }
            Action::Keymap(value) => {
                self.settings.keymap = value;
                return self.save_settings(id);
            }
            Action::IconSize(value) => {
                self.settings.icon_size = value;
                browser.tab_mut().thumbnail_range = 0..0;
                return Task::batch([
                    self.update_thumbnails(id, browser.tab_mut()),
                    self.save_settings(id),
                ]);
            }
            Action::TextSize(value) => {
                self.settings.text_size = value;
                self.refresh_theme();
                return self.save_settings(id);
            }
            Action::SidebarWidth(value) => {
                self.settings.sidebar_width = value;
                return self.save_settings(id);
            }
            Action::InspectorWidth(value) => {
                self.settings.inspector_width = value;
                return self.save_settings(id);
            }
            Action::RestoreSession(value) => {
                self.settings.restore_session = value;
                return self.save_settings(id);
            }
            Action::PreviewHex(value) => {
                self.settings.preview_hex = value;
                // L'aperçu en place est refait avec le nouveau choix.
                browser.tab_mut().clear_previews();
                let task = self.update_preview(id, browser, false);
                return Task::batch([self.save_settings(id), task]);
            }
            Action::Form(command) => {
                let value = match command {
                    TextCommand::Rename => {
                        let Some(entry) = browser
                            .tab()
                            .slot()
                            .current()
                            .filter(|entry| entry.trash.is_none())
                        else {
                            return Task::none();
                        };
                        entry.name.to_str().unwrap_or_default().to_owned()
                    }
                    TextCommand::Compress => {
                        let paths = selected_paths(browser);
                        if paths.is_empty() || local_destination(browser).is_none() {
                            return Task::none();
                        }
                        crate::archive::suggested_name(&paths)
                    }
                    _ => String::new(),
                };
                browser.status = None;
                browser.dialog = Some(Dialog::Text { command, value });
                return focus_input(input_id(id, "form"));
            }
            Action::FormInput(value) => {
                if let Some(Dialog::Text { value: input, .. }) = &mut browser.dialog {
                    *input = value;
                }
            }
            Action::SubmitForm => return self.submit_form(id, browser),
            Action::Dismiss => {
                if matches!(browser.dialog, Some(Dialog::Tour(_))) {
                    return self.action(id, browser, Action::TourFinish);
                }
                // Mode Disposition : Échap lâche le bloc saisi, puis quitte
                // le mode.
                if browser.dialog.is_none()
                    && let Some(arrange) = &mut browser.arrange
                {
                    if arrange.grab.take().is_none() {
                        browser.arrange = None;
                    }
                    return Task::none();
                }
                if browser.dialog.take().is_none() {
                    if browser.path_input.take().is_some()
                        || std::mem::take(&mut browser.show_search)
                    {
                        return Task::none();
                    }
                    return self.action(id, browser, Action::ClearSelection);
                }
            }
            Action::Copy(cut) => {
                browser.dialog = None;
                let paths = selected_paths(browser);
                if !paths.is_empty() {
                    // Presse-papiers système (bureau, Nautilus, Dolphin…),
                    // et une copie interne au cas où il serait injoignable.
                    self.clipboard = Some(Clipboard {
                        paths: paths.clone(),
                        cut,
                    });
                    self.clipboard_files = Some(true);
                    return Task::perform(
                        async move {
                            tokio::task::spawn_blocking(move || {
                                hyprdesk_files::clipboard::write(&paths, cut)
                                    .map_err(|e| e.to_string())
                            })
                            .await
                            .map_err(|e| e.to_string())
                            .and_then(|r| r)
                        },
                        // Une erreur ne se montre pas : la copie interne sert.
                        |result| {
                            if let Err(e) = result {
                                eprintln!("hyprdesk-scout: clipboard: {e}");
                            }
                            Message::Noop
                        },
                    );
                }
            }
            Action::Paste => {
                if local_destination(browser).is_none() {
                    return self.unavailable_destination(browser);
                }
                return Task::perform(
                    async {
                        tokio::task::spawn_blocking(hyprdesk_files::clipboard::read)
                            .await
                            .map_err(|e| e.to_string())
                            .and_then(|r| r.map_err(|e| e.to_string()))
                    },
                    move |result| Message::Pasted(id, result),
                );
            }
            Action::Duplicate => {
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
            Action::OtherPane(cut) => {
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
            Action::CopyPath => {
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
            Action::Link(symbolic) => {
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
            Action::OpenWith(app_id) => {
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
            Action::OpenWithDialog => {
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
            Action::OpenWithFilter(value) => {
                if let Some(Dialog::OpenWith { filter, .. }) = &mut browser.dialog {
                    *filter = value;
                }
            }
            Action::OpenWithAlways(value) => {
                if let Some(Dialog::OpenWith { always, .. }) = &mut browser.dialog {
                    *always = value;
                }
            }
            Action::ArchiveFormat(format) => {
                if let Some(Dialog::Text {
                    command: TextCommand::Compress,
                    value,
                }) = &mut browser.dialog
                {
                    *value = crate::archive::with_format(value, format);
                }
                return focus_input(input_id(id, "form"));
            }
            Action::Extract => {
                browser.dialog = None;
                let archives: Vec<PathBuf> = selected_paths(browser)
                    .into_iter()
                    .filter(|path| crate::archive::is_archive(path) && !path.is_dir())
                    .collect();
                if local_destination(browser).is_none() {
                    return self.unavailable_destination(browser);
                }
                return self.enqueue(Operation::Extract(archives));
            }
            Action::Terminal => {
                browser.dialog = None;
                let directory = browser
                    .tab()
                    .slot()
                    .current()
                    .filter(|entry| entry.is_dir() && entry.trash.is_none())
                    .map(|entry| entry.path.clone())
                    .unwrap_or_else(|| browser.primary_path(&self.roots.home));
                let (program, args) = self.terminal_command();
                return external(id, program, args, Some(directory));
            }
            Action::Trash => {
                browser.dialog = None;
                return self.enqueue(Operation::Trash(selected_paths(browser)));
            }
            Action::Restore => {
                browser.dialog = None;
                return self.enqueue(Operation::Restore(selected_trash(browser)));
            }
            Action::Purge => {
                let items = selected_trash(browser);
                if !items.is_empty() {
                    browser.dialog = Some(Dialog::Purge(items));
                }
            }
            Action::EmptyTrash => {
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
            Action::Erase => {
                let paths = selected_paths(browser);
                if !paths.is_empty() {
                    browser.dialog = Some(Dialog::Erase(paths));
                }
            }
            Action::ConfirmPurge => match browser.dialog.take() {
                Some(Dialog::Purge(items)) => return self.enqueue(Operation::Purge(items)),
                Some(Dialog::EmptyTrash {
                    items: Some(items), ..
                }) if !self.emptying_trash() => {
                    return self.enqueue(Operation::EmptyTrash(items));
                }
                Some(Dialog::Erase(paths)) => return self.enqueue(Operation::Erase(paths)),
                _ => {}
            },
            Action::Transfer(collision) => {
                if let Some(Dialog::Transfer {
                    sources,
                    destination,
                    cut,
                }) = browser.dialog.take()
                {
                    // Fichiers coupés collés : le presse-papiers est vidé.
                    if cut && self.pending_cut.take().is_some_and(|p| p == sources) {
                        self.clipboard = None;
                        self.clipboard_files = Some(false);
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
            Action::Undo => {
                browser.dialog = None;
                if let Some(items) = self.undo.pop() {
                    return self.enqueue(Operation::Undo(items));
                }
            }
            Action::CancelJob => {
                for job in self.jobs.iter().filter(|job| {
                    job.outcome.is_none() && (job.privileged || Some(job.id) == self.active_job)
                }) {
                    job.cancel.store(true, Ordering::Relaxed);
                }
            }
            Action::QuickLook => return self.quicklook(id, browser),
            Action::RefreshOccupancy => return self.refresh_occupancy(id, browser),
            Action::Play => {
                self.play(id, browser);
                return Task::none();
            }
            Action::Zoom(_)
            | Action::Rotate
            | Action::Fullscreen
            | Action::LookStep(_)
            | Action::PreviewPage(_) => {}
        }
        Task::none()
    }

    pub fn network_busy(&self) -> bool {
        self.network_job.is_some()
    }

    pub fn emptying_trash(&self) -> bool {
        self.jobs
            .iter()
            .any(|job| job.outcome.is_none() && matches!(job.operation, Operation::EmptyTrash(_)))
    }

    fn backup_selection(
        &mut self,
        id: window::Id,
        browser: &mut Browser,
        request: crate::backup::Request,
    ) -> Task<Message> {
        if !self.settings.plugins.backup || !self.backup_available || self.backup_busy {
            return Task::none();
        }
        self.backup_busy = true;
        browser.status = None;
        browser.dialog = Some(Dialog::Backup);
        Task::perform(crate::backup::selections(request), move |result| {
            Message::BackupReady(id, result)
        })
    }

    fn backup_timeline(&mut self, id: window::Id, request: u64) -> Option<&mut backup::Timeline> {
        match &mut self.browsers.get_mut(&id)?.dialog {
            Some(Dialog::TimeMachine(timeline)) if timeline.request == request => Some(timeline),
            _ => None,
        }
    }

    fn network_task(
        &mut self,
        id: window::Id,
        work: impl Future<Output = Result<NetworkChange, String>> + Send + 'static,
    ) -> Task<Message> {
        let (send, receive) = tokio::sync::oneshot::channel();
        let operation = self.id();
        self.network_job = Some(NetworkJob {
            id: operation,
            cancel: Some(send),
        });
        let message = self.lang.get("Cancelled").to_owned();
        Task::perform(
            async move {
                let mut result = tokio::select! {
                    result = work => result,
                    _ = receive => Err(message),
                };
                // Once the mount completed, finish recording its credential before publishing the result.
                if let Ok(NetworkChange::Mounted(connection)) = &mut result {
                    connection.remember_password().await;
                }
                result
            },
            move |result| Message::NetworkReady(id, operation, result),
        )
    }

    fn search_place(&self, root: PathBuf, input: &str) -> Place {
        let (backend, query) = self.settings.plugins.backend(input);
        if query.is_empty() {
            Place::Local(root)
        } else {
            Place::Search {
                root,
                query: query.into(),
                backend,
            }
        }
    }

    fn submit_form(&mut self, id: window::Id, browser: &mut Browser) -> Task<Message> {
        let Some(Dialog::Text { command, value }) = &browser.dialog else {
            return Task::none();
        };
        let (command, value) = (*command, value.clone());
        if matches!(command, TextCommand::SaveSearch) {
            if let Place::Search {
                root,
                query,
                backend,
            } = browser.tab().place()
                && !value.trim().is_empty()
            {
                self.settings.smart.push(SavedSearch {
                    name: value,
                    root: encode_path(root),
                    query: query.clone(),
                    backend: *backend,
                });
                browser.dialog = None;
                return self.save_settings(id);
            }
            return Task::none();
        }
        if !valid_name(&value) {
            browser.status = Some(self.lang.get("Invalid file name").into());
            return Task::none();
        }
        if matches!(command, TextCommand::Compress) {
            if crate::archive::format_of(&value).is_none() {
                browser.status = Some(self.lang.get("Unknown archive format").into());
                return Task::none();
            }
            let Some(destination) = local_destination(browser) else {
                return self.unavailable_destination(browser);
            };
            let sources = selected_paths(browser);
            browser.dialog = None;
            return self.enqueue(Operation::Compress {
                sources,
                archive: destination.join(value),
            });
        }
        let operation = match command {
            TextCommand::Folder | TextCommand::File => {
                let Some(parent) = local_destination(browser) else {
                    return self.unavailable_destination(browser);
                };
                Operation::Create {
                    parent,
                    name: value,
                    directory: matches!(command, TextCommand::Folder),
                }
            }
            TextCommand::Rename => {
                let Some(entry) = browser
                    .tab()
                    .slot()
                    .current()
                    .filter(|entry| entry.trash.is_none())
                else {
                    return Task::none();
                };
                Operation::Rename {
                    source: entry.path.clone(),
                    name: value,
                }
            }
            TextCommand::SaveSearch | TextCommand::Compress => unreachable!(),
        };
        browser.dialog = None;
        self.enqueue(operation)
    }

    fn unavailable_destination(&self, browser: &mut Browser) -> Task<Message> {
        browser.dialog = None;
        browser.status = Some(
            self.lang
                .get("The destination must be a local folder")
                .into(),
        );
        Task::none()
    }

    fn move_cursor(
        &mut self,
        id: window::Id,
        browser: &mut Browser,
        delta: isize,
        extend: bool,
    ) -> Task<Message> {
        let tab = browser.tab_mut();
        tab.preview_page = 1;
        let slot = tab.slot();
        if slot.entries.is_empty() {
            return Task::none();
        }
        let index = slot
            .cursor
            .map_or(0, |idx| idx.saturating_add_signed(delta))
            .min(slot.entries.len() - 1);
        if tab.mode == Mode::Columns && !extend {
            let (tab_id, slot) = (tab.id, tab.active);
            let select = self.select_entry(id, browser, tab_id, slot, index, (false, false));
            let scroll = self.reveal_cursor(browser.tab_mut(), slot);
            return Task::batch([select, scroll]);
        }
        tab.slot_mut().select(index, extend, false);
        let scroll = self.reveal_cursor(tab, tab.active);
        Task::batch([
            scroll,
            self.update_thumbnails(id, tab),
            self.update_preview(id, browser, false),
        ])
    }

    fn quicklook(&mut self, id: window::Id, browser: &mut Browser) -> Task<Message> {
        browser.dialog = None;
        if let Some(look) = browser.quicklook {
            return window::close(look);
        }
        if browser.tab().slot().current().is_none() && browser.tab().reveal.is_none() {
            return Task::none();
        }
        let (look, open) = window::open(window_settings(
            Size::new(830., 610.),
            crate::desktop::QUICK_LOOK_ID,
        ));
        self.looks.insert(
            look,
            Look {
                browser: id,
                zoom: 1.,
                turns: 0,
                full: false,
            },
        );
        browser.quicklook = Some(look);
        Task::batch([
            open.map(|_| Message::Noop),
            self.update_preview(id, browser, true),
        ])
    }

    fn refresh_occupancy(&mut self, id: window::Id, browser: &mut Browser) -> Task<Message> {
        let tab = browser.tab_mut();
        let Some(entry) = tab.slot().current().cloned() else {
            return Task::none();
        };
        self.update_occupancy(id, tab, &entry, true)
    }

    fn look_action(&mut self, id: window::Id, action: Action) -> Task<Message> {
        let Some(look) = self.looks.get_mut(&id) else {
            return Task::none();
        };
        match action {
            Action::Dismiss | Action::QuickLook => return window::close(id),
            Action::Zoom(amount) => {
                look.zoom = if amount == 0. {
                    1.
                } else {
                    (look.zoom + amount).clamp(1., 4.)
                }
            }
            Action::Rotate => look.turns = (look.turns + 1) % 4,
            Action::Fullscreen => {
                look.full = !look.full;
                return window::set_mode(
                    id,
                    if look.full {
                        window::Mode::Fullscreen
                    } else {
                        window::Mode::Windowed
                    },
                );
            }
            Action::RefreshOccupancy => {
                let browser = look.browser;
                return self.with_browser(browser, |app, browser_state| {
                    app.refresh_occupancy(browser, browser_state)
                });
            }
            Action::Play => {
                let browser = look.browser;
                return self.with_browser(browser, |app, browser_state| {
                    app.play(browser, browser_state);
                    Task::none()
                });
            }
            Action::PreviewPage(delta) => {
                let browser = look.browser;
                return self.with_browser(browser, |app, browser_state| {
                    let tab = browser_state.tab_mut();
                    let page = tab
                        .preview_page
                        .saturating_add_signed(delta)
                        .clamp(1, 10_000);
                    if page == tab.preview_page {
                        return Task::none();
                    }
                    tab.preview_page = page;
                    tab.clear_previews();
                    app.update_preview(browser, browser_state, true)
                });
            }
            Action::LookStep(delta) => {
                let browser_id = look.browser;
                look.zoom = 1.;
                look.turns = 0;
                return self.with_browser(browser_id, |app, browser| {
                    app.move_cursor(browser_id, browser, delta, false)
                });
            }
            Action::OpenSelected => {
                let browser = look.browser;
                return self.with_browser(browser, |app, browser_state| {
                    app.action(browser, browser_state, Action::OpenSelected)
                });
            }
            _ => {}
        }
        Task::none()
    }

    /// Dépose des éléments glissés dans un dossier : déplacés sur le même
    /// volume, copiés vers un autre ; Ctrl copie, Maj déplace. Un nom déjà
    /// pris passe par la confirmation habituelle (conflits).
    fn drop_into(
        &mut self,
        browser: &mut Browser,
        paths: Vec<PathBuf>,
        destination: PathBuf,
        keys: hyprdesk_files::transfer::Keys,
    ) -> Task<Message> {
        use hyprdesk_files::transfer;
        let sources = transfer::droppable(paths, &destination);
        let Some(first) = sources.first() else {
            return Task::none();
        };
        let cut = transfer::cut(keys, first, &destination);
        if transfer::conflicts(&sources, &destination) {
            browser.dialog = Some(Dialog::Transfer {
                sources,
                destination,
                cut,
            });
            return Task::none();
        }
        self.enqueue(Operation::Transfer {
            sources,
            destination,
            cut,
            collision: Collision::Stop,
        })
    }

    fn enqueue(&mut self, operation: Operation) -> Task<Message> {
        let total = operation.len();
        if total == 0 {
            return Task::none();
        }
        let id = self.id();
        self.jobs.push_back(Job {
            id,
            total,
            progress: operations::Progress::default(),
            cancel: Cancel::default(),
            outcome: None,
            operation,
            privileged: false,
        });
        while self.jobs.len() > 36 && self.jobs.front().is_some_and(|job| job.outcome.is_some()) {
            self.jobs.pop_front();
        }
        self.start_job()
    }

    fn start_job(&mut self) -> Task<Message> {
        if self.active_job.is_some() {
            return Task::none();
        }
        let Some(job) = self
            .jobs
            .iter()
            .find(|job| job.outcome.is_none() && !job.privileged)
        else {
            return Task::none();
        };
        let (id, operation, cancel) = (job.id, job.operation.clone(), job.cancel.clone());
        self.active_job = Some(id);
        let (sender, receiver) = tokio::sync::watch::channel(operations::Progress::default());
        let db = self.roots.data.join("tags.sqlite");
        let task = Task::perform(
            async move {
                tokio::task::spawn_blocking(move || {
                    let mut outcome = operations::execute(operation, &cancel, |done| {
                        let _ = sender.send(done);
                    });
                    if !outcome.relocations.is_empty() {
                        let reconcile = || -> Result<(), String> {
                            let mut store = crate::metadata::Store::open(&db, false)?;
                            for (from, to) in &outcome.relocations {
                                store.relocate(from, to)?;
                            }
                            Ok(())
                        };
                        if let Err(error) = reconcile() {
                            outcome.errors.push(error);
                        }
                    }
                    outcome
                })
                .await
                .unwrap_or_else(|error| Outcome {
                    errors: vec![error.to_string()],
                    ..Outcome::default()
                })
            },
            move |outcome| Message::JobDone(id, outcome),
        );
        let progress = iced::futures::stream::unfold(receiver, move |mut rx| async move {
            rx.changed().await.ok()?;
            let value = *rx.borrow_and_update();
            Some((Message::JobProgress(id, value), rx))
        });
        Task::batch([task, Task::stream(progress)])
    }

    /// L'action d'un raccourci, selon l'endroit : dans la corbeille,
    /// supprimer ne peut être que définitif.
    fn command_action(&self, browser: &Browser, command: Command) -> Action {
        let trash = matches!(browser.tab().place(), Place::Trash);
        match command {
            Command::Back => Action::Back,
            Command::Forward => Action::Forward,
            Command::Parent => Action::Parent,
            Command::Home => Action::Navigate(Route::Local(self.roots.home.clone())),
            Command::Open => Action::OpenSelected,
            Command::Rename => Action::Form(TextCommand::Rename),
            Command::Properties => Action::Properties,
            Command::Trash | Command::Erase if trash => Action::Purge,
            Command::Trash => Action::Trash,
            Command::Erase => Action::Erase,
            Command::EmptyTrash => Action::EmptyTrash,
            Command::NewFolder => Action::Form(TextCommand::Folder),
            Command::NewWindow => Action::NewWindow,
            Command::NewTab => Action::NewTab,
            Command::ReopenTab => Action::ReopenTab,
            Command::CloseTab => Action::CloseTab(browser.pane().active),
            Command::EditPath => Action::EditPath,
            Command::Search => Action::FocusSearch,
            Command::Hidden => Action::Hidden,
            Command::SelectAll => Action::SelectAll,
            Command::Copy => Action::Copy(false),
            Command::Cut => Action::Copy(true),
            Command::Paste => Action::Paste,
            Command::Undo => Action::Undo,
            Command::Duplicate => Action::Duplicate,
            Command::Reload => Action::Reload,
            Command::QuickLook => Action::QuickLook,
            Command::Palette => Action::Palette,
            Command::Favorite => Action::AddFavorite,
            Command::Tour => Action::Tour,
            Command::Actions => Action::Actions,
            Command::View(mode) => Action::Mode(mode),
            Command::Split => Action::Split,
            Command::Sidebar => Action::Sidebar,
            Command::Inspector => Action::Inspector,
        }
    }

    fn key(
        &mut self,
        id: window::Id,
        key: Key,
        modifiers: Modifiers,
        captured: bool,
    ) -> Task<Message> {
        if self.looks.contains_key(&id) {
            return match key {
                Key::Named(Named::Escape | Named::Space) => self.look_action(id, Action::Dismiss),
                Key::Named(Named::ArrowLeft | Named::ArrowUp) => {
                    self.look_action(id, Action::LookStep(-1))
                }
                Key::Named(Named::ArrowRight | Named::ArrowDown) => {
                    self.look_action(id, Action::LookStep(1))
                }
                Key::Named(Named::F11) => self.look_action(id, Action::Fullscreen),
                _ => Task::none(),
            };
        }
        self.with_browser(id, |app, browser| {
            if key == Key::Named(Named::Escape) {
                return app.action(id, browser, Action::Dismiss);
            }
            // Barre d'adresse : Tab complète, les flèches choisissent parmi
            // les propositions (MLG-518).
            if browser.path_input.is_some() && !modifiers.control() && !modifiers.alt() {
                match key {
                    Key::Named(Named::Tab) if !modifiers.shift() => {
                        return app.action(id, browser, Action::PathComplete(None));
                    }
                    Key::Named(Named::ArrowDown) if !browser.path_completions.is_empty() => {
                        return app.action(id, browser, Action::PathPick(1));
                    }
                    Key::Named(Named::ArrowUp) if !browser.path_completions.is_empty() => {
                        return app.action(id, browser, Action::PathPick(-1));
                    }
                    _ => {}
                }
            }
            if captured {
                return Task::none();
            }
            if key == Key::Named(Named::Tab) && !modifiers.control() {
                return if modifiers.shift() {
                    operation::focus_previous()
                } else {
                    operation::focus_next()
                };
            }
            if matches!(browser.dialog, Some(Dialog::Tour(_))) {
                return match key {
                    Key::Named(Named::Enter | Named::ArrowRight) => {
                        app.action(id, browser, Action::TourNext)
                    }
                    Key::Named(Named::ArrowLeft) => app.action(id, browser, Action::TourBack),
                    _ => Task::none(),
                };
            }
            if browser.dialog.is_some() {
                if key == Key::Named(Named::Enter)
                    && matches!(browser.dialog, Some(Dialog::Text { .. }))
                {
                    return app.action(id, browser, Action::SubmitForm);
                }
                // Entrée choisit le bouton mis en avant : « Conserver les deux ».
                if key == Key::Named(Named::Enter)
                    && matches!(browser.dialog, Some(Dialog::Transfer { .. }))
                {
                    return app.action(id, browser, Action::Transfer(Collision::KeepBoth));
                }
                return Task::none();
            }
            // Raccourcis du jeu choisi (MLG-559), puis le déplacement.
            if let Some(command) = app.settings.keymap.resolve(&key, modifiers) {
                let action = app.command_action(browser, command);
                return app.action(id, browser, action);
            }
            let shift = modifiers.shift();
            let action = if modifiers.control() && !modifiers.alt() {
                let pane = browser.pane();
                match key {
                    Key::Named(Named::Tab) => {
                        let len = pane.tabs.len();
                        Action::Tab((pane.active + if shift { len - 1 } else { 1 }) % len)
                    }
                    _ => return Task::none(),
                }
            } else if modifiers.alt() || modifiers.control() {
                return Task::none();
            } else {
                let mode = browser.tab().mode;
                let stride = if mode == Mode::Icons {
                    grid_columns(browser.tab().slot().scroll.width, app.settings.icon_size) as isize
                } else {
                    1
                };
                match key {
                    Key::Named(Named::ArrowUp) => Action::MoveCursor(-stride, shift),
                    Key::Named(Named::ArrowDown) => Action::MoveCursor(stride, shift),
                    Key::Named(Named::ArrowLeft | Named::ArrowRight) if mode == Mode::Columns => {
                        let tab = browser.tab_mut();
                        let next = tab.active.saturating_add_signed(
                            if key == Key::Named(Named::ArrowLeft) {
                                -1
                            } else {
                                1
                            },
                        );
                        if next >= tab.slots.len() {
                            return Task::none();
                        }
                        tab.active = next;
                        if tab.slot().cursor.is_none() {
                            tab.slot_mut().select(0, false, false);
                        }
                        return app.update_preview(id, browser, false);
                    }
                    Key::Named(Named::ArrowLeft) => Action::MoveCursor(-1, shift),
                    Key::Named(Named::ArrowRight) => Action::MoveCursor(1, shift),
                    Key::Named(Named::Home) => Action::MoveCursor(isize::MIN, shift),
                    Key::Named(Named::End) => Action::MoveCursor(isize::MAX, shift),
                    _ => return Task::none(),
                }
            };
            app.action(id, browser, action)
        })
    }
}

fn events(event: Event, status: event::Status, id: window::Id) -> Option<Message> {
    match event {
        Event::Window(window::Event::Focused) => Some(Message::Focused(id)),
        Event::Window(window::Event::Resized(size)) => Some(Message::Resize(id, size)),
        Event::Window(window::Event::CloseRequested) => Some(Message::Close(id)),
        Event::Window(window::Event::Closed) => Some(Message::Closed(id)),
        Event::Window(window::Event::FileDropped(path)) => Some(Message::Drop(id, path)),
        Event::Keyboard(keyboard::Event::ModifiersChanged(modifiers)) => {
            Some(Message::Modifiers(id, modifiers))
        }
        Event::Keyboard(keyboard::Event::KeyPressed { key, modifiers, .. }) => Some(Message::Key(
            id,
            key,
            modifiers,
            status == event::Status::Captured,
        )),
        _ => None,
    }
}

fn window_settings(size: Size, id: &str) -> window::Settings {
    window::Settings {
        size,
        position: window::Position::Centered,
        min_size: Some(Size::new(590., 420.)),
        exit_on_close_request: false,
        platform_specific: window::settings::PlatformSpecific {
            application_id: id.into(),
            ..Default::default()
        },
        ..Default::default()
    }
}

/// Le glissé en cours, s'il en est un vraiment (le pointeur a bougé) : un
/// relâchement sans glissé sur un dossier n'est pas un dépôt.
fn take_drag(browser: &mut Browser) -> Option<Drag> {
    if browser.drag.as_ref().is_some_and(|drag| drag.active) {
        browser.drag.take()
    } else {
        None
    }
}

fn selected_paths(browser: &Browser) -> Vec<PathBuf> {
    let slot = browser.tab().slot();
    slot.entries
        .iter()
        .filter(|entry| entry.trash.is_none() && slot.selected.contains(&entry.path))
        .map(|entry| entry.path.clone())
        .collect()
}

/// Types MIME distincts de la sélection, pour « Ouvrir avec » (MLG-564).
pub fn selection_mimes(browser: &Browser) -> Vec<String> {
    let slot = browser.tab().slot();
    let mut mimes: Vec<String> = Vec::new();
    for entry in slot
        .entries
        .iter()
        .filter(|entry| entry.trash.is_none() && slot.selected.contains(&entry.path))
    {
        let mime = crate::apps::mime_of(&entry.path, entry.is_dir());
        if !mimes.contains(&mime) {
            mimes.push(mime);
            if mimes.len() > 16 {
                break;
            }
        }
    }
    mimes
}

fn selected_trash(browser: &Browser) -> Vec<trash::TrashItem> {
    let slot = browser.tab().slot();
    slot.entries
        .iter()
        .filter(|entry| slot.selected.contains(&entry.path))
        .filter_map(|entry| entry.trash.clone())
        .collect()
}

impl App {
    /// Propositions pour la saisie `value` de la barre d'adresse, lues hors
    /// du fil de l'interface (MLG-518).
    fn path_completions(&self, id: window::Id, browser: &Browser, value: String) -> Task<Message> {
        let cwd = browser.primary_path(&self.roots.home);
        let home = self.roots.home.clone();
        Task::perform(
            async move {
                let asked = value.clone();
                let found = tokio::task::spawn_blocking(move || {
                    crate::complete::complete(&asked, &cwd, &home)
                })
                .await
                .unwrap_or_default();
                (value, found)
            },
            move |(value, found)| Message::PathCompletions(id, value, found),
        )
    }

    /// Icônes des éléments affichés pas encore cherchées : cherchées hors du
    /// fil de l'interface, une fois par nom.
    fn want_entry_icons(&mut self, entries: &[crate::model::Entry]) -> Task<Message> {
        let names: std::collections::HashSet<String> = entries
            .iter()
            .flat_map(|entry| self.desktop.entry_names(entry))
            .collect();
        let Some(request) = self.desktop.want(names) else {
            return Task::none();
        };
        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || crate::desktop::resolve(request))
                    .await
                    .unwrap_or_default()
            },
            |(generation, found)| Message::IconsResolved(generation, found),
        )
    }
}

/// Touches tenues : Ctrl copie, Maj déplace.
/// Demande au bureau hyprdesk ce qui est sous le pointeur, pour des éléments
/// lâchés hors de la fenêtre (MLG-515).
fn ask_desktop(
    id: window::Id,
    paths: Vec<PathBuf>,
    keys: hyprdesk_files::transfer::Keys,
) -> Task<Message> {
    Task::perform(
        async move {
            let asked = paths.clone();
            let result = tokio::task::spawn_blocking(move || {
                hyprdesk_files::bridge::ask_desktop(&asked, keys)
            })
            .await
            .map_err(|e| e.to_string())
            .and_then(|r| r.map_err(|e| e.to_string()));
            (paths, keys, result)
        },
        move |(paths, keys, result)| Message::DesktopDrop(id, paths, keys, result),
    )
}

fn keys_of(browser: &Browser) -> hyprdesk_files::transfer::Keys {
    hyprdesk_files::transfer::Keys {
        ctrl: browser.modifiers.control(),
        shift: browser.modifiers.shift(),
    }
}

/// Point hors de la fenêtre (coordonnées de la fenêtre).
fn outside(size: iced::Size, at: iced::Point) -> bool {
    at.x < 0. || at.y < 0. || at.x > size.width || at.y > size.height
}

fn local_destination(browser: &Browser) -> Option<PathBuf> {
    if let Place::Local(path) = browser.tab().place() {
        Some(path.clone())
    } else {
        None
    }
}

fn search_input(place: &Place, default: SearchBackend) -> String {
    match place {
        Place::Search {
            backend: SearchBackend::Indexed,
            query,
            ..
        } => format!(":f {query}"),
        Place::Search { query, .. } if default == SearchBackend::Indexed => {
            format!(":local {query}")
        }
        Place::Search { query, .. } => query.clone(),
        _ => String::new(),
    }
}

pub fn location_label(place: &Place, home: &Path, lang: Lang) -> String {
    match place {
        Place::Local(path) if path == home => lang.get("Home").into(),
        Place::Local(path) => display_name(path),
        Place::Trash => lang.get("Trash").into(),
        Place::Search { query, .. } => query.clone(),
    }
}

pub fn input_id(id: window::Id, name: &str) -> String {
    format!("scout-{id}-{name}")
}

pub fn scroll_id(tab: u64, slot: usize, generation: u64) -> String {
    format!("scout-scroll-{tab}-{slot}-{generation}")
}

pub fn column_scroll_id(tab: u64) -> String {
    format!("scout-columns-{tab}")
}

pub fn film_id(tab: u64) -> String {
    format!("scout-film-{tab}")
}

pub fn thumb_edge(mode: Mode, icon_size: f32) -> u32 {
    if mode == Mode::Gallery || icon_size > 64. {
        256
    } else {
        128
    }
}

fn focus_input(id: String) -> Task<Message> {
    operation::focus(id.clone()).chain(operation::select_all(id))
}

fn reveal_offset(offset: f32, extent: f32, index: usize, pitch: f32) -> f32 {
    let top = index as f32 * pitch;
    if top < offset {
        top
    } else if extent > 0. && top + pitch > offset + extent {
        (top + pitch - extent).max(0.)
    } else if extent == 0. && top > 250. {
        top
    } else {
        offset
    }
}

fn scroll_vertical(id: String, y: f32) -> Task<Message> {
    operation::scroll_to(
        id,
        AbsoluteOffset {
            x: None,
            y: Some(y),
        },
    )
}

fn persist(
    path: PathBuf,
    value: impl serde::Serialize + Send + 'static,
    sequence: u64,
    revision: Revision,
    id: Option<window::Id>,
) -> Task<Message> {
    Task::perform(
        async move {
            let mut latest = revision.lock_owned().await;
            if sequence < *latest {
                return Ok(());
            }
            *latest = sequence;
            tokio::task::spawn_blocking(move || {
                let _latest = latest;
                config::save(&path, &value)
            })
            .await
            .map_err(|e| e.to_string())?
        },
        move |result| Message::Feedback(id, result),
    )
}

/// L'application qui ouvre `path` au double clic : la première pour son
/// type (mimeapps.list, puis les applications qui le déclarent), hors
/// HyprFiles lui-même.
pub fn default_app<'a>(
    apps: &'a crate::apps::Catalog,
    path: &Path,
) -> Option<&'a crate::apps::DesktopApp> {
    apps.for_mime(&crate::apps::mime_of(path, false))
        .into_iter()
        .find(|app| app.id != crate::desktop::APP_ID)
}

fn external(
    id: window::Id,
    program: std::ffi::OsString,
    args: Vec<std::ffi::OsString>,
    directory: Option<PathBuf>,
) -> Task<Message> {
    Task::perform(
        async move {
            tokio::task::spawn_blocking(move || {
                let mut command = std::process::Command::new(&program);
                command.args(args);
                if let Some(directory) = directory {
                    command.current_dir(directory);
                }
                let mut child = command
                    .stdin(std::process::Stdio::null())
                    .stdout(std::process::Stdio::null())
                    .stderr(std::process::Stdio::null())
                    .spawn()
                    .map_err(|e| format!("{} · {e}", program.to_string_lossy()))?;
                std::thread::spawn(move || {
                    let _ = child.wait();
                });
                Ok(())
            })
            .await
            .map_err(|e| e.to_string())?
        },
        move |result| Message::Feedback(Some(id), result),
    )
}

pub fn palette_actions(lang: Lang, query: &str) -> Vec<(&'static str, Action)> {
    let query = query.trim().to_lowercase();
    let actions = [
        ("Open in terminal", Action::Terminal),
        ("Open with…", Action::OpenWithDialog),
        ("Compress…", Action::Form(TextCommand::Compress)),
        ("Extract here", Action::Extract),
        ("New tab", Action::NewTab),
        ("New window", Action::NewWindow),
        ("Create folder", Action::Form(TextCommand::Folder)),
        ("Create file", Action::Form(TextCommand::File)),
        ("Refresh", Action::Reload),
        ("Show hidden files", Action::Hidden),
        ("Add to favorites", Action::AddFavorite),
        ("Quick Look", Action::QuickLook),
        ("Get Info", Action::Properties),
        ("Edit path", Action::EditPath),
        ("Search", Action::FocusSearch),
        ("Split view", Action::Split),
        ("Operations", Action::Jobs),
        ("Settings", Action::Settings),
        ("Arrange blocks…", Action::Arrange(true)),
        ("Icons", Action::Mode(Mode::Icons)),
        ("List", Action::Mode(Mode::List)),
        ("Columns", Action::Mode(Mode::Columns)),
        ("Gallery", Action::Mode(Mode::Gallery)),
    ];
    let mut scored: Vec<_> = actions
        .into_iter()
        .filter_map(|(label, action)| {
            let translated = lang.get(label);
            let text = translated.to_lowercase();
            let score = text.find(&query).or_else(|| {
                let mut chars = text.char_indices();
                query.chars().try_fold(20, |score, wanted| {
                    chars
                        .find(|(_, c)| *c == wanted)
                        .map(|(idx, _)| score + idx)
                })
            })?;
            Some((score, translated, action))
        })
        .collect();
    scored.sort_by_key(|&(score, _, _)| score);
    scored
        .into_iter()
        .map(|(_, label, action)| (label, action))
        .collect()
}
