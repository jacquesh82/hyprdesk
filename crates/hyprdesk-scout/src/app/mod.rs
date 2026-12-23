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
    network::{self, NetworkForm},
    operations::{self, Collision, Operation, Outcome, Step},
    plugins::{self, Protocol, SearchBackend},
    preview::{self, Preview, Thumbnails},
    udisks::{self, Change as VolumeChange, Volume, VolumeId},
    watch,
    zoom::Zoom,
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

pub(crate) mod archive;
mod chooser;
mod files;
mod folder_views;
mod info;
mod nav;
mod net;
mod panel;
mod peek;
mod pick;
mod prefs;
mod service;
mod shell;
mod state;
mod tabs;
mod tags;
mod zoom;

#[derive(Debug, Clone)]
pub enum Message {
    Act(window::Id, Action),
    /// Contenu lu d'une colonne (`slot`) d'un onglet, pour cette génération.
    Loaded {
        window: window::Id,
        tab: u64,
        slot: usize,
        generation: u64,
        result: Result<Listing, String>,
    },
    Previewed {
        window: window::Id,
        tab: u64,
        generation: u64,
        path: PathBuf,
        result: Result<Preview, String>,
    },
    /// Événement du lecteur de l'aperçu ; `request` : numéro de la lecture.
    Player {
        window: window::Id,
        tab: u64,
        request: u64,
        event: crate::player::Event,
    },
    Occupied {
        window: window::Id,
        tab: u64,
        generation: u64,
        path: PathBuf,
        result: Result<crate::occupancy::Occupancy, crate::occupancy::Failure>,
    },
    /// Place libre du volume d'un dossier (MLG-585).
    FreeSpace {
        window: window::Id,
        tab: u64,
        path: PathBuf,
        space: Option<(u64, u64)>,
    },
    /// Les sommes de contrôle calculées (MLG-582).
    Checksummed {
        window: window::Id,
        tab: u64,
        generation: u64,
        path: PathBuf,
        result: Result<crate::checksum::Sums, String>,
    },
    Thumbnails {
        window: window::Id,
        tab: u64,
        generation: u64,
        values: Vec<(preview::Key, Option<iced::widget::image::Handle>)>,
    },
    /// Défilement d'une colonne : décalage vertical et taille visible.
    Scroll {
        window: window::Id,
        tab: u64,
        slot: usize,
        generation: u64,
        offset: f32,
        size: Size,
    },
    /// Défilement de la pellicule de la galerie : décalage et largeur.
    Film {
        window: window::Id,
        tab: u64,
        generation: u64,
        offset: f32,
        width: f32,
    },
    Resize(window::Id, Size),
    Focused(window::Id),
    /// Touche appuyée ; `captured` : un champ de saisie l'a déjà prise.
    Key {
        window: window::Id,
        key: Key,
        modifiers: Modifiers,
        captured: bool,
    },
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
    /// Contenu d'une sélection multiple des Informations (MLG-732).
    InfoSummary {
        window: window::Id,
        generation: u64,
        result: Option<crate::occupancy::Occupancy>,
    },
    /// Un geste des Informations a fini (droits, recompression).
    InfoDone {
        window: window::Id,
        result: Result<String, String>,
    },
    BackupHistory(window::Id, u64, Result<Vec<backup::Version>, String>),
    BackupChecked(window::Id, u64, Result<Vec<PathBuf>, String>),
    BackupRestored(window::Id, u64, Result<Vec<backup::RestoreResult>, String>),
    TrashSnapshot(
        window::Id,
        u64,
        Result<Vec<operations::TrashSnapshotItem>, String>,
    ),
    Begin(Request),
    /// Le portail a renoncé au choix de cette fenêtre (MLG-597).
    ChooserGone(window::Id),
    /// Fenêtre de choix ouverte : ses poignées Wayland, pour la rattacher à
    /// l'application (MLG-600).
    ChooserWindow(window::Id, Option<hyprdesk_dnd::Handles>),
    Opened(window::Id, Result<Entry, String>, OpenTarget),
    /// Contenu d'une archive lu pour sa fenêtre (MLG-592) : fenêtre,
    /// lecture, résultat.
    ArchiveListed(
        window::Id,
        u64,
        Result<crate::archive_content::Listing, archive::ListError>,
    ),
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
    DesktopDrop {
        window: window::Id,
        paths: Vec<PathBuf>,
        keys: hyprdesk_files::transfer::Keys,
        result: Result<Option<hyprdesk_files::bridge::DeskTarget>, String>,
    },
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

pub use info::{page as info_page, pages as info_pages};
pub use state::{BackupState, ClipState, NetState, StorageState};
use state::{DragOut, NetworkJob};

type Revision = Arc<tokio::sync::Mutex<u64>>;

pub struct App {
    pub roots: Roots,
    pub settings: Settings,
    pub lang: Lang,
    pub browsers: HashMap<window::Id, Browser>,
    pub looks: HashMap<window::Id, Look>,
    /// Fenêtres d'archive (MLG-592).
    pub archives: HashMap<window::Id, crate::browser::ArchiveView>,
    pub user_dirs: Vec<(String, PathBuf)>,
    pub palette: Option<Palette>,
    pub desktop: crate::desktop::Desktop,
    /// Applications du poste et préférences par type, pour « Ouvrir avec »
    /// (MLG-564) ; relues à chaque fenêtre et à « Ouvrir avec… ».
    pub apps: Arc<crate::apps::Catalog>,
    tour_offer: bool,
    pub design: crate::theme::Design,
    theme: Theme,
    pub thumbnails: Thumbnails,
    pub jobs: VecDeque<Job>,
    /// Volumes et disques du poste.
    pub storage: StorageState,
    pub backup: BackupState,
    /// Montages et connexions réseau.
    pub net: NetState,
    /// Presse-papiers de fichiers.
    pub clip: ClipState,
    /// Glissé sorti de la fenêtre (bureau hyprdesk, autres applications).
    drag_out: DragOut,
    /// Historique (MLG-602) : ce qu'Annuler défait, ce que Rétablir refait.
    pub undo: Vec<Vec<Step>>,
    /// HyprTerm présent (MLG-593) ; « Autre commande… » choisie dans le
    /// plugin Terminal, le temps de la saisir.
    pub hyprterm: bool,
    pub terminal_custom: bool,
    /// Le texte de la commande tel que saisi (ses espaces compris).
    pub terminal_draft: Option<String>,
    pub redo: Vec<Vec<Step>>,
    pub next_id: u64,
    pub active_job: Option<u64>,
    io: Arc<tokio::sync::Semaphore>,
    decode: Arc<tokio::sync::Semaphore>,
    settings_revision: Revision,
    /// Vue retenue pour chaque dossier ; `views_valid` : son fichier a pu
    /// être lu.
    pub views: crate::folder_views::FolderViews,
    views_valid: bool,
    views_revision: Revision,
    session_revision: Revision,
    settings_valid: bool,
    startup_error: Option<String>,
    server: Option<Arc<ipc::Server>>,
    focused: Option<window::Id>,
    /// Sélection dite au bureau (aperçu du Panorama, MLG-735).
    published: HashSet<PathBuf>,
    /// Dernière fois que le retour du clavier l'a fait redire.
    said_again: Option<std::time::Instant>,
}

const START_SIZE: Size = Size::new(1140., 725.);

impl App {
    pub fn boot(
        roots: Roots,
        request: Request,
        server: Option<Arc<ipc::Server>>,
    ) -> (Self, Task<Message>) {
        let (mut settings, startup_error) = Settings::load(&roots).map_or_else(
            |error| (Settings::default(), Some(error)),
            |settings| (settings, None),
        );
        let (views, views_error) = crate::folder_views::FolderViews::load(&roots.state)
            .map_or_else(|error| (Default::default(), Some(error)), |v| (v, None));
        let views_valid = views_error.is_none();
        let palette = (settings.appearance == Appearance::Hyprdesk)
            .then(|| hyprdesk_theme_client::ThemeClient::new().palette().ok())
            .flatten();
        let desktop = crate::desktop::Desktop::initial();
        settings.follow_desktop(desktop.preferences.as_ref());
        let design =
            crate::theme::Design::new(&settings, palette.as_ref(), desktop.preferences.as_ref());
        let theme = crate::theme::theme(design);
        let tour_offer =
            !settings.tour_seen && matches!(request, Request::Open { .. } | Request::Restore);
        let mut app = Self {
            tour_offer,
            design,
            theme,
            user_dirs: roots.user_dirs(),
            storage: StorageState {
                mounts: fs::mounts(),
                ..Default::default()
            },
            backup: BackupState {
                available: crate::backup::available(),
                ..Default::default()
            },
            net: NetState::default(),
            clip: ClipState::default(),
            drag_out: DragOut::default(),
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
            archives: HashMap::new(),
            palette,
            thumbnails: Thumbnails::default(),
            jobs: VecDeque::new(),
            undo: vec![],
            redo: vec![],
            hyprterm: crate::preview::executable(crate::terminal::KNOWN[0].program),
            terminal_custom: false,
            terminal_draft: None,
            next_id: 1,
            active_job: None,
            io: Arc::new(tokio::sync::Semaphore::new(4)),
            decode: Arc::new(tokio::sync::Semaphore::new(2)),
            settings_revision: Revision::default(),
            views,
            views_valid,
            views_revision: Revision::default(),
            session_revision: Revision::default(),
            settings_valid: startup_error.is_none(),
            startup_error: startup_error.or(views_error),
            server,
            focused: None,
            published: HashSet::new(),
            said_again: None,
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

    /// Un onglet sur ce lieu, dans la vue retenue pour lui, sinon `mode`.
    fn new_tab(&mut self, place: Place, mode: Mode) -> Tab {
        let mut tab = Tab::new(self.id(), place, mode);
        self.recall_view(&mut tab, mode);
        tab
    }

    fn new_browser(&mut self, tabs: Vec<Tab>, active: usize) -> Task<Message> {
        self.open_browser(tabs, active, START_SIZE, crate::desktop::APP_ID, |_| {
            Task::none()
        })
    }

    /// Ouvre une fenêtre de fichiers ; `then` part une fois la fenêtre là
    /// (un focus donné avant serait perdu).
    fn open_browser(
        &mut self,
        tabs: Vec<Tab>,
        active: usize,
        size: Size,
        app_id: &str,
        then: impl FnOnce(window::Id) -> Task<Message>,
    ) -> Task<Message> {
        let (id, open) = window::open(window_settings(size, app_id));
        let then = then(id);
        let mut browser = Browser::new(Pane::new(tabs, active), size);
        browser.status = self.startup_error.take();
        if std::mem::take(&mut self.tour_offer) && browser.status.is_none() {
            browser.dialog = Some(Dialog::Tour(0));
        }
        let index = browser.tab().slots.len() - 1;
        let load = self.load(id, browser.tab_mut(), index);
        self.browsers.insert(id, browser);
        // Dès l'ouverture : le pointeur Wayland de HyprFiles doit avoir vu
        // l'appui qui lancera un glissé (MLG-561).
        let ready = open
            .then(|id| {
                window::run(id, |w| hyprdesk_dnd::handles(w))
                    .map(move |handles| Message::WlDragReady(id, handles))
            })
            .chain(then);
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
                    let run: Vec<std::ffi::OsString> = std::mem::take(&mut argv);
                    let (program, args) =
                        crate::terminal::command(&self.terminal_line(), None, &run);
                    argv = std::iter::once(program).chain(args).collect();
                }
                let mut argv = argv.into_iter();
                let program = argv.next()?;
                Some(external(id, program, argv.collect(), None))
            })
            .collect::<Vec<_>>();
        Task::batch(tasks)
    }

    /// La commande du terminal (MLG-593) : celle choisie dans le plugin,
    /// sinon celle du bureau, sinon HyprTerm, sinon `xdg-terminal-exec`.
    pub fn terminal_line(&self) -> Vec<String> {
        crate::terminal::resolve(
            &self.settings.terminal,
            self.desktop
                .preferences
                .as_ref()
                .map_or(&[] as &[String], |d| d.terminal.as_slice()),
            self.hyprterm,
        )
    }

    pub fn title(&self, id: window::Id) -> String {
        if let Some(view) = self.archives.get(&id) {
            return format!(
                "{} · {}",
                view.path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default(),
                self.settings.name
            );
        }
        if self.looks.contains_key(&id) {
            self.lang.get("Quick Look").to_owned()
        } else if let Some(chooser) = self.browsers.get(&id).and_then(|b| b.chooser.as_ref()) {
            chooser.ask.window_title(self.lang.french())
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
            Subscription::run(udisks::subscription).map(Message::Volumes),
        ];
        if let Some(server) = &self.server {
            values.push(
                Subscription::run_with(server.clone(), ipc::subscription).map(Message::Begin),
            );
        }
        if self.settings.appearance == Appearance::Hyprdesk {
            values.push(Subscription::run(watch::palette).map(Message::Palette));
        }
        if let Some(data) = self.roots.data.parent() {
            values.push(
                Subscription::run_with(
                    (
                        hyprdesk_theme_client::desktop::published_path(),
                        hyprdesk_theme_client::desktop::smartui_apps(data),
                    ),
                    crate::desktop::watch,
                )
                .map(Message::Desktop),
            );
        }
        if self.settings.file_manager_dbus {
            values.push(Subscription::run(crate::dbus::subscription).map(
                |request| match request {
                    Ok(request) => Message::Begin(request),
                    Err(error) => Message::Feedback(None, Err(error)),
                },
            ));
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
                values.push(
                    Subscription::run_with((*id, paths), watch::directories)
                        .map(|(id, paths)| Message::Watch(id, paths)),
                );
            }
            // Les lectures en cours : une par onglet qui en a une.
            for tab in browser.panes.iter().flat_map(|p| &p.tabs) {
                if let Some(player) = tab.player.as_ref().filter(|p| !p.stopped) {
                    values.push(
                        Subscription::run_with(player.request.clone(), crate::player::stream).map(
                            |update| Message::Player {
                                window: update.window,
                                tab: update.tab,
                                request: update.request,
                                event: update.event,
                            },
                        ),
                    );
                }
            }
        }
        // Une animation montrée (GIF, APNG, WebP) : redessiner au rythme de
        // sa plus courte image, rien sinon (MLG-603).
        let tick = self
            .browsers
            .values()
            .flat_map(|browser| browser.panes.iter().map(|pane| pane.tab()))
            .filter_map(|tab| match &tab.preview {
                Some((_, Ok(Preview::Animation { frames, .. }))) => Some(frames.tick()),
                _ => None,
            })
            .min();
        if let Some(tick) = tick {
            values.push(
                iced::time::every(tick.max(std::time::Duration::from_millis(20)))
                    .map(|_| Message::Noop),
            );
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
        // Place libre du volume, relue à chaque lecture du dossier racine
        // de l'onglet (MLG-585) ; un montage réseau muet n'attend pas.
        let free = match (&place, index) {
            (Place::Local(path), 0) => {
                let path = path.clone();
                Task::perform(
                    {
                        let path = path.clone();
                        async move {
                            let work = tokio::task::spawn_blocking(move || {
                                crate::status::free_space(&path)
                            });
                            tokio::time::timeout(std::time::Duration::from_secs(2), work)
                                .await
                                .ok()
                                .and_then(Result::ok)
                                .flatten()
                        }
                    },
                    move |space| Message::FreeSpace {
                        window: id,
                        tab,
                        path: path.clone(),
                        space,
                    },
                )
            }
            _ => Task::none(),
        };
        let listing = Task::perform(
            async move {
                let _permit = pool.acquire().await.map_err(|e| e.to_string())?;
                // Un bout de chemin (MLG-601) : l'index d'abord (il cherche
                // aussi dans les chemins), le parcours du disque s'il ne
                // donne rien ; un bout ancré (`/`, `~/`, `./`) se suit
                // directement.
                let fragment = match &place {
                    Place::Search { query, .. } => crate::fs::path_fragment(query),
                    _ => None,
                };
                let indexed = if let Place::Search {
                    root,
                    backend: SearchBackend::Indexed,
                    ..
                } = &place
                    && let Some(fragment) = &fragment
                {
                    if index_enabled && !crate::fs::anchored(fragment) {
                        let asked = fragment.trim_end_matches('/');
                        match tokio::fs::canonicalize(root).await {
                            Ok(root) => plugins::query_index(asked, index_socket.as_deref(), &root)
                                .await
                                .ok()
                                .map(|mut answer| {
                                    answer
                                        .paths
                                        .retain(|p| crate::fs::matches_fragment(p, fragment));
                                    answer
                                })
                                .filter(|answer| !answer.paths.is_empty()),
                            Err(_) => None,
                        }
                    } else {
                        None
                    }
                } else if let Place::Search {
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
            move |result| Message::Loaded {
                window: id,
                tab,
                slot: index,
                generation,
                result,
            },
        );
        Task::batch([listing, free])
    }

    /// L'inspecteur, le Coup d'œil ou les Propriétés montrent l'aperçu, quelle
    /// que soit la vue.
    fn previews_open(inspector: bool, browser: &Browser) -> bool {
        inspector
            || browser.quicklook.is_some()
            || matches!(browser.dialog, Some(Dialog::Properties))
    }

    /// Rend les aperçus que plus rien ne montre (Coup d'œil ou Propriétés
    /// fermés) : une image animée tient des dizaines de Mio, et la redessiner
    /// réveillait la fenêtre à chaque image (MLG-636).
    fn release_previews(inspector: bool, browser: &mut Browser) {
        if Self::previews_open(inspector, browser) {
            return;
        }
        for tab in browser.panes.iter_mut().flat_map(|pane| &mut pane.tabs) {
            if !tab.mode.previews() {
                tab.clear_preview();
            }
        }
    }

    fn update_preview(
        &mut self,
        id: window::Id,
        browser: &mut Browser,
        force: bool,
    ) -> Task<Message> {
        // Les Informations suivent la sélection (MLG-732).
        let info = self.sync_info(id, browser);
        let preview = self.update_preview_only(id, browser, force);
        Task::batch([info, preview])
    }

    fn update_preview_only(
        &mut self,
        id: window::Id,
        browser: &mut Browser,
        force: bool,
    ) -> Task<Message> {
        Self::chooser_follow(browser);
        let enabled = force
            || Self::previews_open(self.settings.inspector, browser)
            || browser.tab().mode.previews();
        let tab = browser.tab_mut();
        let current = tab
            .slot()
            .current()
            .filter(|_| enabled && tab.slot().selected.len() == 1)
            .cloned();
        let Some(entry) = current else {
            tab.clear_previews();
            return Task::none();
        };
        let occupancy = self.update_occupancy(id, tab, &entry, false);
        if tab.checksums.as_ref().is_some_and(|c| c.path != entry.path) {
            tab.clear_checksums();
        }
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
        tab.magnifier = crate::zoom::Magnifier::default();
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
            move |result| Message::Previewed {
                window: id,
                tab: tab_id,
                generation,
                path: path.clone(),
                result,
            },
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
            move |result| Message::Occupied {
                window: id,
                tab: tab_id,
                generation,
                path: path.clone(),
                result,
            },
        )
    }

    /// Lance le calcul des sommes de contrôle du fichier choisi (MLG-582) ;
    /// rien s'il tourne déjà ou s'il est fait. La somme collée est gardée.
    fn compute_checksums(&mut self, id: window::Id, browser: &mut Browser) -> Task<Message> {
        if !self.settings.plugins.checksum {
            return Task::none();
        }
        let tab = browser.tab_mut();
        let Some(entry) = tab.slot().current().filter(|e| !e.is_dir()).cloned() else {
            return Task::none();
        };
        let state = tab
            .checksums
            .take()
            .filter(|c| c.path == entry.path)
            .unwrap_or_else(|| crate::browser::Checksums {
                path: entry.path.clone(),
                ..Default::default()
            });
        if state.busy || state.result.as_ref().is_some_and(Result::is_ok) {
            tab.checksums = Some(state);
            return Task::none();
        }
        if let Some(cancel) = tab.checksum_cancel.take() {
            cancel.store(true, Ordering::Relaxed);
        }
        let generation = self.id();
        tab.checksum_generation = generation;
        tab.checksums = Some(crate::browser::Checksums {
            busy: true,
            result: None,
            ..state
        });
        let cancel = Cancel::default();
        tab.checksum_cancel = Some(cancel.clone());
        let path = entry.path.clone();
        let tab_id = tab.id;
        Task::perform(
            {
                let path = path.clone();
                async move {
                    tokio::task::spawn_blocking(move || crate::checksum::compute(&path, &cancel))
                        .await
                        .unwrap_or_else(|error| Err(error.to_string()))
                }
            },
            move |result| Message::Checksummed {
                window: id,
                tab: tab_id,
                generation,
                path: path.clone(),
                result,
            },
        )
    }

    fn update_thumbnails(&mut self, id: window::Id, tab: &mut Tab) -> Task<Message> {
        let mode = tab.mode;
        let (icon, row) = self.sizes(tab);
        let slot = tab.slot();
        let range = match mode {
            Mode::Icons => {
                let width = slot.scroll.width.max(1.);
                let columns = grid_columns(width, icon);
                grid_entries(
                    slot.entries.len(),
                    columns,
                    grid_pitch(icon, self.design.typography.body_size),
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
            Mode::List if row >= ROW_THUMBNAILS => visible(
                slot.entries.len(),
                list_pitch(row, self.design.typography.body_size),
                slot.scroll.offset,
                slot.scroll.height.max(300.),
            ),
            _ => 0..0,
        };
        if range == tab.thumbnail_range {
            return Task::none();
        }
        let edge = thumb_edge(mode, icon);
        let mut queue: Vec<_> = slot.entries[range.clone()]
            .iter()
            .filter(|entry| preview::has_thumbnail(entry))
            .filter_map(|entry| {
                let key = preview::Key::new(entry, edge);
                self.thumbnails.needs(&key).then(|| (key, entry.clone()))
            })
            .take(100)
            .collect();
        // Les images d'abord : une vidéo demande un outil externe.
        queue.sort_by_key(|(_, entry)| preview::is_video(entry));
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
                    preview::thumbnail(&entry, edge, &flag)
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
            Some((
                Message::Thumbnails {
                    window: id,
                    tab: tab_id,
                    generation,
                    values: batch,
                },
                receive,
            ))
        });
        Task::batch([worker, Task::stream(receive)])
    }

    /// `update`, puis la sélection de la fenêtre de devant dite au bureau si
    /// elle a changé, ou si cette fenêtre vient de prendre le clavier (le
    /// bureau a pu montrer la sienne entre-temps).
    pub fn step(&mut self, message: Message) -> Task<Message> {
        // Au plus une fois par seconde : lire le presse-papiers peut prendre
        // et rendre le clavier en boucle (compositeur sans `data-control`).
        let focus = matches!(message, Message::Focused(_))
            && self
                .said_again
                .is_none_or(|t| t.elapsed() >= std::time::Duration::from_secs(1));
        if focus {
            self.said_again = Some(std::time::Instant::now());
        }
        let task = self.update(message);
        if let Some(paths) = self.selection_to_publish(focus) {
            hyprdesk_files::bridge::publish_selection(&paths);
        }
        task
    }

    /// La sélection à dire au bureau ; `None` : rien de nouveau.
    pub(crate) fn selection_to_publish(&mut self, again: bool) -> Option<Vec<PathBuf>> {
        let browser = self.target_window().and_then(|id| self.browsers.get(&id));
        let none = HashSet::new();
        let selected = browser.map_or(&none, |b| &b.tab().slot().selected);
        if *selected == self.published && !(again && !selected.is_empty()) {
            return None;
        }
        let paths = browser.map(selected_paths).unwrap_or_default();
        self.published = selected.clone();
        Some(paths)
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
                    let look = self.browsers.get(&id).and_then(|b| b.quicklook);
                    let front = self.bring_front(look.filter(|_| quicklook).unwrap_or(id));
                    return self.with_browser(id, |app, browser| {
                        let index = browser.pane().tabs.len();
                        browser.pane_mut().tabs.append(&mut tabs);
                        let switch = app.switch_tab(id, browser, index);
                        if properties {
                            browser.dialog = Some(Dialog::Properties);
                        }
                        let look = if quicklook && browser.quicklook.is_none() {
                            app.quicklook(id, browser)
                        } else {
                            Task::none()
                        };
                        Task::batch([front, switch, look])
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
                if self.archives.contains_key(&id) {
                    return self.archive_action(id, action);
                }
                return self.with_browser(id, |app, browser| app.action(id, browser, action));
            }
            Message::Loaded {
                window: id,
                tab: tab_id,
                slot: index,
                generation,
                result,
            } => {
                return self.with_browser(id, |app, browser| {
                    let active = browser.is_active(tab_id);
                    let keeper = browser.chooser.as_ref().map(|c| c.keeper());
                    let Some(tab) = browser.find(tab_id) else {
                        return Task::none();
                    };
                    let filter = tab.filter;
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
                            // Fenêtre de choix : filtre de la demande (MLG-597).
                            if let Some(keeper) = &keeper {
                                slot.entries.retain(|entry| keeper.keeps(entry));
                            }
                            // Filtre par type de la vue.
                            if let Some(kind) = filter {
                                slot.entries.retain(|entry| kind.admits(entry.kind));
                            }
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
            Message::Player {
                window: id,
                tab: tab_id,
                request: number,
                event,
            } => {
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
            Message::Previewed {
                window: id,
                tab: tab_id,
                generation,
                path,
                result,
            } => {
                let mut autoplay = false;
                if let Some(browser) = self.browsers.get_mut(&id) {
                    let looking = browser.quicklook.is_some();
                    if let Some(tab) = browser.find(tab_id)
                        && tab.preview_generation == generation
                        && tab.preview_cancel.is_some()
                    {
                        tab.preview_cancel = None;
                        // Dans le Coup d'œil, un son ou une vidéo part de
                        // lui-même, comme sur macOS (MLG-603).
                        autoplay = looking && matches!(result, Ok(Preview::Media { .. }));
                        tab.preview = Some((path, result));
                    }
                }
                if autoplay {
                    return self.with_browser(id, |app, browser| {
                        app.play(id, browser);
                        Task::none()
                    });
                }
            }
            Message::Occupied {
                window: id,
                tab: tab_id,
                generation,
                path,
                result,
            } => {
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
            Message::FreeSpace {
                window: id,
                tab: tab_id,
                path,
                space,
            } => {
                if let Some(tab) = self.browsers.get_mut(&id).and_then(|b| b.find(tab_id)) {
                    tab.free_space = space
                        .filter(|_| matches!(tab.place(), Place::Local(p) if *p == path))
                        .map(|(free, total)| (path, free, total));
                }
            }
            Message::Checksummed {
                window: id,
                tab: tab_id,
                generation,
                path,
                result,
            } => {
                if let Some(tab) = self.browsers.get_mut(&id).and_then(|b| b.find(tab_id))
                    && tab.checksum_generation == generation
                    && let Some(state) = tab.checksums.as_mut()
                    && state.path == path
                {
                    tab.checksum_cancel = None;
                    state.busy = false;
                    if result.as_ref().err().map(String::as_str) != Some("Cancelled") {
                        state.result = Some(result);
                    }
                }
            }
            Message::Thumbnails {
                window: id,
                tab,
                generation,
                values,
            } => {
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
            Message::Scroll {
                window: id,
                tab,
                slot,
                generation,
                offset,
                size,
            } => {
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
            Message::Film {
                window: id,
                tab,
                generation,
                offset,
                width,
            } => {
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
            Message::ClipboardFiles(files) => self.clip.files = files,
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
            Message::DesktopDrop {
                window: id,
                paths,
                keys,
                result,
            } => {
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
                    Err(_) => {
                        self.clip
                            .internal
                            .as_ref()
                            .map(|c| hyprdesk_files::clipboard::Files {
                                paths: c.paths.clone(),
                                cut: c.cut,
                            })
                    }
                };
                let Some(files) = files else {
                    self.clip.files = Some(false);
                    return Task::none();
                };
                return self.with_browser(id, |app, browser| {
                    let Some(destination) = local_destination(browser) else {
                        return app.unavailable_destination(browser);
                    };
                    app.clip.pending_cut = files.cut.then(|| files.paths.clone());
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
                    browser.field_ctrl &= modifiers.control();
                } else if let Some(look) = self.looks.get_mut(&id) {
                    look.ctrl = modifiers.control();
                }
            }
            Message::Key {
                window: id,
                key,
                modifiers,
                captured,
            } => {
                return self.key(id, key, modifiers, captured);
            }
            Message::Close(id) => return self.close(id),
            Message::Closed(id) => {
                // Fenêtre de choix fermée sans réponse : abandon (MLG-597).
                if let Some(mut chooser) = self.browsers.remove(&id).and_then(|b| b.chooser) {
                    chooser.send(&hyprdesk_files::chooser::Reply::Cancelled);
                    #[cfg(target_os = "linux")]
                    hyprdesk_dnd::dialog::detach(id);
                }
                self.archives.remove(&id);
                hyprdesk_dnd::unregister(id);
                if let Some(look) = self.looks.remove(&id)
                    && let Some(browser) = self.browsers.get_mut(&look.browser)
                {
                    browser.quicklook = None;
                    // Le Coup d'œil fermé, sa lecture s'arrête avec lui.
                    for tab in browser.panes.iter_mut().flat_map(|pane| &mut pane.tabs) {
                        tab.player = None;
                    }
                    Self::release_previews(self.settings.inspector, browser);
                }
                if self.browsers.is_empty() && self.looks.is_empty() && self.archives.is_empty() {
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
                let mut view = Task::none();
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
                    view = self.follow_desktop();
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
                return Task::batch([view, self.want_entry_icons(&entries)]);
            }
            Message::ArchiveListed(id, generation, result) => {
                return self.archive_listed(id, generation, result);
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
                    .net
                    .job
                    .as_ref()
                    .is_none_or(|current| current.id != job)
                {
                    return Task::none();
                }
                self.net.job = None;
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
                        self.net
                            .mounts
                            .retain(|item| item.server.uri != mount.server.uri);
                        self.net.mounts.push(mount);
                        self.storage.mounts = fs::mounts();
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
                        self.net.mounts.retain(|mount| mount.server.uri != uri);
                        self.storage.mounts = fs::mounts();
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
                self.storage.disks = volumes;
                self.storage.mounts = fs::mounts();
            }
            Message::VolumeReady(id, volume, result) => {
                self.storage.jobs.remove(&volume);
                self.storage.mounts = fs::mounts();
                if let Ok(change) = &result
                    && let Some(entry) = self
                        .storage
                        .disks
                        .iter_mut()
                        .find(|entry| entry.id == volume)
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
            Message::InfoSummary {
                window,
                generation,
                result,
            } => self.info_summary(window, generation, result),
            Message::InfoDone { window, result } => self.info_done(window, result),
            Message::BackupReady(id, result) => {
                self.backup.busy = false;
                match result {
                    Ok(sources) => {
                        self.backup.sources = sources;
                        self.backup.listed = true;
                    }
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
                let steps = std::mem::take(&mut outcome.undo);
                // Un dossier renommé ou déplacé garde sa vue.
                let mut relocated = false;
                for step in &steps {
                    if let Step::Moved { from, path, .. } = step {
                        relocated |= self.views.relocate(from, path);
                    }
                }
                let views = if relocated {
                    self.save_views(None)
                } else {
                    Task::none()
                };
                match outcome.history {
                    // Annulé : rétablir le refera.
                    Some(false) => self.redo.extend((!steps.is_empty()).then_some(steps)),
                    // Rétabli : annulable de nouveau.
                    Some(true) => self.undo.extend((!steps.is_empty()).then_some(steps)),
                    // Une nouvelle opération : ce qui était défait ne se
                    // refait plus.
                    None if !steps.is_empty() => {
                        self.undo.push(steps);
                        self.redo.clear();
                    }
                    None => {}
                }
                for stack in [&mut self.undo, &mut self.redo] {
                    if stack.len() > 32 {
                        stack.remove(0);
                    }
                }
                let mut retry = None;
                let mut focus = Task::none();
                // Archives chiffrées (MLG-586) : leur mot de passe est
                // demandé dans la fenêtre active, l'extraction reprend ensuite.
                let locked = std::mem::take(&mut outcome.locked);
                if !locked.is_empty()
                    && let Some(window) = self.target_window()
                    && let Some(browser) = self.browsers.get_mut(&window)
                {
                    browser.dialog = Some(Dialog::Unlock {
                        archives: locked,
                        password: Default::default(),
                        wrong: outcome.wrong_password,
                    });
                    focus = focus_input(input_id(window, "unlock"));
                }
                if let Some(operation) = self
                    .jobs
                    .iter()
                    .find(|job| job.id == id)
                    .map(|job| job.operation.clone())
                {
                    self.archive_job_done(&operation, &outcome);
                }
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
                return Task::batch(tasks.into_iter().chain([self.start_job(), focus, views]));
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
                        browser.column_grab = None;
                        if let Some(arrange) = &mut browser.arrange {
                            arrange.grab = None;
                        }
                        self.drag_out.layout = None;
                        self.drag_out.wayland = None;
                        if std::mem::take(&mut self.drag_out.ghost) {
                            hyprdesk_files::bridge::show_ghost(&[]);
                        }
                    }
                    PointerEvent::Move(at) => {
                        // Largeur de colonne en direct ; écrite au
                        // relâchement.
                        if let Some(grab) = browser.column_grab {
                            self.settings
                                .list_columns
                                .set_width(grab.column, grab.width_at(at.x));
                        }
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
                            if out != self.drag_out.ghost {
                                self.drag_out.ghost = out;
                                hyprdesk_files::bridge::show_ghost(if out {
                                    &drag.paths
                                } else {
                                    &[]
                                });
                            }
                            if !out {
                                self.drag_out.layout = None;
                            }
                        }
                        // Sorti au-dessus d'une autre application : un vrai
                        // glissé Wayland, qu'elle peut prendre (MLG-561).
                        // Au-dessus du bureau, le glissé reste interne.
                        if let Some(drag) = browser.drag.as_ref()
                            && drag.active
                            && outside(browser.size, at)
                            && self.drag_out.wayland.is_none()
                        {
                            let layout = self
                                .drag_out
                                .layout
                                .get_or_insert_with(crate::hyprland::drag_layout);
                            if layout.as_ref().is_none_or(|l| l.over_window(at))
                                && hyprdesk_dnd::start(id, &drag.paths)
                            {
                                self.drag_out.wayland =
                                    Some((id, drag.paths.clone(), keys_of(browser)));
                                browser.drag = None;
                            }
                        }
                    }
                    // Après les cibles de dépôt : ce qui reste n'a pas été
                    // déposé. Un appui sans glissé réduit enfin la sélection.
                    PointerEvent::LeftRelease => {
                        if let Some(grab) = browser.column_grab.take() {
                            let moved = self.settings.list_columns.width(grab.column) != grab.start;
                            return if moved {
                                self.save_settings(id)
                            } else {
                                Task::none()
                            };
                        }
                        // Bloc lâché hors de tout emplacement : il reste où
                        // il était.
                        if let Some(arrange) = &mut browser.arrange {
                            arrange.grab = None;
                        }
                        if std::mem::take(&mut self.drag_out.ghost) {
                            hyprdesk_files::bridge::show_ghost(&[]);
                        }
                        // Lâché hors de la fenêtre : peut-être sur le bureau
                        // hyprdesk, à qui l'on demande ce qui est sous le
                        // pointeur (MLG-515).
                        self.drag_out.layout = None;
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
                if std::mem::take(&mut self.drag_out.ghost) {
                    hyprdesk_files::bridge::show_ghost(&[]);
                }
                match outcome {
                    // Un texte n'a pas de place dans un dossier.
                    hyprdesk_dnd::Event::Received { .. } | hyprdesk_dnd::Event::Text { .. } => {}
                    hyprdesk_dnd::Event::Dropped(id) => {
                        if self
                            .drag_out
                            .wayland
                            .as_ref()
                            .is_some_and(|(from, ..)| *from == id)
                        {
                            self.drag_out.wayland = None;
                        }
                    }
                    // Personne n'en a voulu : peut-être lâché sur le bureau,
                    // qui ne parle que le pont (MLG-515).
                    hyprdesk_dnd::Event::Refused(id) => {
                        if let Some((from, paths, keys)) = self.drag_out.wayland.take()
                            && from == id
                        {
                            return ask_desktop(id, paths, keys);
                        }
                    }
                }
            }
            Message::ChooserGone(id) => return self.chooser_gone(id),
            Message::ChooserWindow(id, handles) => return self.chooser_window(id, handles),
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
            let front = self.bring_front(id);
            let dropped = self.with_browser(id, |app, browser| {
                let Some(destination) = local_destination(browser) else {
                    return app.unavailable_destination(browser);
                };
                app.drop_into(browser, paths, destination, keys)
            });
            return Task::batch([dropped, front]);
        }
        if matches!(
            request,
            Request::Restore | Request::Settings | Request::Plugins
        ) && let Some(id) = self.request_window()
        {
            let front = self.bring_front(id);
            let panel = match request {
                Request::Settings => self.with_browser(id, |app, browser| {
                    app.action(id, browser, Action::Panel(PanelAction::Settings))
                }),
                Request::Plugins => self.with_browser(id, |app, browser| {
                    app.action(id, browser, Action::Service(ServiceAction::Plugins))
                }),
                _ => Task::none(),
            };
            return Task::batch([panel, front]);
        }
        let (place, dialog) = match request {
            Request::Restore => (Place::Local(self.roots.home.clone()), None),
            Request::Settings => (
                Place::Local(self.roots.home.clone()),
                Some(Dialog::Settings),
            ),
            Request::Plugins => {
                self.net.ready = Protocol::ALL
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
            Request::Choose { ask, reply } => return self.open_chooser(*ask, reply),
        };
        if let Some(id) = self.request_window() {
            let front = self.bring_front(id);
            return self.with_browser(id, |app, browser| {
                Task::batch([
                    front,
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
                        .map(|path| match path.parent().map(Path::to_owned) {
                            Some(parent) if reveal || !path.is_dir() => {
                                (Place::Local(parent), Some(path))
                            }
                            _ => (Place::Local(path), None),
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
        let mut recent: Vec<window::Id> = self
            .browsers
            .iter()
            .filter(|(_, b)| b.chooser.is_none())
            .map(|(id, _)| *id)
            .collect();
        recent.sort_unstable_by(|a, b| b.cmp(a));
        self.focused
            .into_iter()
            .chain(recent)
            .filter(|id| self.browsers.get(id).is_some_and(|b| b.chooser.is_none()))
            .find(|&id| titles.contains(&self.title(id)))
    }

    /// Fenêtre devant les autres, clavier et souris compris. `gain_focus` ne
    /// fait rien sous Wayland : la demande passe par Hyprland. À appeler avant
    /// de toucher à la fenêtre, reconnue à son titre actuel.
    pub(super) fn bring_front(&self, id: window::Id) -> Task<Message> {
        let focus = window::gain_focus(id);
        let Some(address) = crate::hyprland::address_of(&self.title(id)) else {
            return focus;
        };
        let front = Task::perform(
            async move {
                let _ = tokio::task::spawn_blocking(move || {
                    crate::hyprland::bring_front(&address);
                })
                .await;
            },
            |_| Message::Noop,
        );
        Task::batch([focus, front])
    }

    fn target_window(&self) -> Option<window::Id> {
        // Une fenêtre de choix (MLG-597) ne reçoit pas les demandes d'ailleurs.
        let ordinary = |id: &window::Id| self.browsers.get(id).is_some_and(|b| b.chooser.is_none());
        self.focused
            .filter(ordinary)
            .or_else(|| self.browsers.keys().copied().filter(ordinary).max())
    }

    /// « Coller » a de quoi coller : des fichiers dans le presse-papiers
    /// système, ou la copie interne s'il est injoignable.
    pub fn can_paste(&self) -> bool {
        self.clip.files.unwrap_or(self.clip.internal.is_some())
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
        Self::release_previews(self.settings.inspector, &mut browser);
        self.browsers.insert(id, browser);
        task
    }

    fn close(&mut self, id: window::Id) -> Task<Message> {
        if self.looks.contains_key(&id) || self.archives.contains_key(&id) {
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
        // Les fenêtres de choix (MLG-597) ne sont pas de la session ; sans
        // autre fenêtre, la session d'avant reste telle quelle.
        let ordinary = self
            .browsers
            .values()
            .filter(|b| b.chooser.is_none())
            .count();
        if ordinary == 0 {
            return Task::none();
        }
        let mut values: Vec<_> = self
            .browsers
            .iter()
            .filter(|(_, browser)| browser.chooser.is_none())
            .filter(|(id, _)| Some(**id) != skip || ordinary == 1)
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
        let remembers = self.remembers(browser);
        let tab = browser.tab_mut();
        // Le même dossier, relu ou rouvert : sa vue reste comme elle est.
        let moved = tab.place() != &place;
        let columns = (tab.mode == Mode::Columns)
            .then(|| tab.slots[0].place.root().map(Path::to_path_buf))
            .flatten();
        tab.navigate(place, record);
        if remembers && moved {
            self.enter_folder(tab, columns.as_deref());
        }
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
        // Fenêtre de choix (MLG-597) : ouvrir un fichier le choisit.
        if browser.chooser.is_some() && target == OpenTarget::Current && !entry.is_dir() {
            return self.chooser_open_file(id, browser, entry);
        }
        if entry.is_dir() {
            let place = Place::Local(entry.path);
            match target {
                OpenTarget::Current => self.navigate(id, browser, place, true),
                OpenTarget::Tab => self.push_tab(id, browser, place, self.mode_elsewhere(browser)),
                OpenTarget::Window => {
                    let tab = self.new_tab(place, self.mode_elsewhere(browser));
                    self.new_browser(vec![tab], 0)
                }
            }
        } else if entry.kind == Kind::Special {
            self.quicklook(id, browser)
        } else if self.settings.plugins.archive && crate::archive::is_archive(&entry.path) {
            // Plugin Compression : une archive ouverte montre son contenu,
            // où l'on choisit quoi extraire et où (MLG-592) ; « Extraire
            // ici » reste au menu, les applications d'archives dans « Ouvrir
            // avec ».
            self.open_archive(id, entry.path)
        } else {
            // L'application par défaut d'après le type que donne le nom
            // (shared-mime-info), comme « Ouvrir avec » : `xdg-open` hors
            // bureau connu lit le contenu par `file`, et un .blend compressé
            // y devient application/zstd, confié au gestionnaire d'archives.
            // Catalogue pas encore lu ou type sans application : `xdg-open`.
            let apps = self.apps.clone();
            match default_app(&apps, &entry.path) {
                Some(app) => {
                    remember_recent(
                        vec![entry.path.clone()],
                        (app.name.clone(), app.exec.clone()),
                    );
                    self.launch_app(id, app, &[entry.path])
                }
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
        let (icon_size, row_size) = self.sizes(tab);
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
                index / grid_columns(view.scroll.width, icon_size),
                grid_pitch(icon_size, self.design.typography.body_size),
            )
        } else {
            (
                index,
                list_pitch(row_size, self.design.typography.body_size),
            )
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
            && !matches!(action, Action::Panel(PanelAction::Dismiss))
        {
            browser.dialog = None;
        }
        match action {
            Action::Nav(action) => self.nav_action(id, browser, action),
            Action::Tab(action) => self.tabs_action(id, browser, action),
            Action::Pick(action) => self.pick_action(id, browser, action),
            Action::Shell(action) => self.shell_action(id, browser, action),
            Action::Service(action) => self.service_action(id, browser, action),
            Action::Net(action) => self.net_action(id, browser, action),
            Action::Panel(action) => self.panel_action(id, browser, action),
            Action::Tag(action) => self.tags_action(id, browser, action),
            Action::Pref(action) => self.prefs_action(id, browser, action),
            Action::File(action) => self.files_action(id, browser, action),
            Action::Peek(action) => self.peek_action(id, browser, action),
            // Gestes de la fenêtre d'archive, jamais d'un navigateur.
            Action::Archive(_) => Task::none(),
            Action::Chooser(action) => self.chooser_action(id, browser, action),
        }
    }

    pub fn network_busy(&self) -> bool {
        self.net.job.is_some()
    }

    pub fn emptying_trash(&self) -> bool {
        self.jobs
            .iter()
            .any(|job| job.outcome.is_none() && matches!(job.operation, Operation::EmptyTrash(_)))
    }

    /// `show` : ouvre la fenêtre Sauvegarde ; sinon (Informations) la
    /// liste se met à jour sans rien ouvrir.
    fn backup_selection(
        &mut self,
        id: window::Id,
        browser: &mut Browser,
        request: crate::backup::Request,
        show: bool,
    ) -> Task<Message> {
        if !self.settings.plugins.backup || !self.backup.available || self.backup.busy {
            return Task::none();
        }
        self.backup.busy = true;
        browser.status = None;
        if show {
            browser.dialog = Some(Dialog::Backup);
        }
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
        self.net.job = Some(NetworkJob {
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
            if let Some(problem) = browser.secret.problem() {
                browser.status = Some(self.lang.get(problem).into());
                return Task::none();
            }
            let password = browser.secret.password();
            if password.is_some()
                && !crate::archive::format_of(&value).is_some_and(crate::archive::encryptable)
            {
                browser.status = Some(self.lang.get("Only .zip and .7z can be encrypted").into());
                return Task::none();
            }
            let sources = selected_paths(browser);
            browser.dialog = None;
            browser.secret = Default::default();
            return self.enqueue(Operation::Compress {
                sources,
                archive: destination.join(value),
                password,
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
                magnifier: crate::zoom::Magnifier::default(),
                turns: 0,
                full: false,
                ctrl: browser.modifiers.control(),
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
            Action::Panel(PanelAction::Dismiss) | Action::Peek(PeekAction::QuickLook) => {
                return window::close(id);
            }
            Action::Peek(PeekAction::Magnify(_, action)) => {
                return zoom::magnify(&mut look.magnifier, action);
            }
            Action::Peek(PeekAction::Rotate) => look.turns = (look.turns + 1) % 4,
            Action::Peek(PeekAction::Fullscreen) => {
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
            Action::Peek(PeekAction::OpenArchive(path)) => {
                // L'archive prend la place du Coup d'œil.
                let browser = look.browser;
                return Task::batch([window::close(id), self.open_archive(browser, path)]);
            }
            Action::Peek(PeekAction::RefreshOccupancy) => {
                let browser = look.browser;
                return self.with_browser(browser, |app, browser_state| {
                    app.refresh_occupancy(browser, browser_state)
                });
            }
            Action::Peek(PeekAction::Play) => {
                let browser = look.browser;
                return self.with_browser(browser, |app, browser_state| {
                    app.play(browser, browser_state);
                    Task::none()
                });
            }
            Action::Peek(PeekAction::PreviewPage(delta)) => {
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
            Action::Peek(PeekAction::LookStep(delta)) => {
                let browser_id = look.browser;
                look.magnifier = crate::zoom::Magnifier::default();
                look.turns = 0;
                return self.with_browser(browser_id, |app, browser| {
                    app.move_cursor(browser_id, browser, delta, false)
                });
            }
            Action::Pick(PickAction::OpenSelected) => {
                let browser = look.browser;
                return self.with_browser(browser, |app, browser_state| {
                    app.action(
                        browser,
                        browser_state,
                        Action::Pick(PickAction::OpenSelected),
                    )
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
            Command::Back => Action::Nav(NavAction::Back),
            Command::Forward => Action::Nav(NavAction::Forward),
            Command::Parent => Action::Nav(NavAction::Parent),
            Command::Home => {
                Action::Nav(NavAction::Navigate(Route::Local(self.roots.home.clone())))
            }
            Command::Open => Action::Pick(PickAction::OpenSelected),
            Command::Rename => Action::Panel(PanelAction::Form(TextCommand::Rename)),
            Command::Properties => Action::Panel(PanelAction::Properties),
            Command::Trash | Command::Erase if trash => Action::File(FileAction::Purge),
            Command::Trash => Action::File(FileAction::Trash),
            Command::Erase => Action::File(FileAction::Erase),
            Command::EmptyTrash => Action::File(FileAction::EmptyTrash),
            Command::NewFolder => Action::Panel(PanelAction::Form(TextCommand::Folder)),
            Command::NewWindow => Action::Tab(TabAction::NewWindow),
            Command::NewTab => Action::Tab(TabAction::NewTab),
            Command::ReopenTab => Action::Tab(TabAction::ReopenTab),
            Command::CloseTab => Action::Tab(TabAction::CloseTab(browser.pane().active)),
            Command::EditPath => Action::Nav(NavAction::EditPath),
            Command::Search => Action::Nav(NavAction::FocusSearch),
            Command::Hidden => Action::Nav(NavAction::Hidden),
            Command::SelectAll => Action::Pick(PickAction::SelectAll),
            Command::Copy => Action::File(FileAction::Copy(false)),
            Command::Cut => Action::File(FileAction::Copy(true)),
            Command::Paste => Action::File(FileAction::Paste),
            Command::Undo => Action::File(FileAction::Undo),
            Command::Redo => Action::File(FileAction::Redo),
            Command::Duplicate => Action::File(FileAction::Duplicate),
            Command::Reload => Action::Nav(NavAction::Reload),
            Command::QuickLook => Action::Peek(PeekAction::QuickLook),
            Command::Palette => Action::Panel(PanelAction::Palette),
            Command::Favorite => Action::Shell(ShellAction::AddFavorite),
            Command::Tour => Action::Panel(PanelAction::Tour),
            Command::Actions => Action::Shell(ShellAction::Actions),
            Command::View(mode) => Action::Tab(TabAction::Mode(mode)),
            Command::Split => Action::Tab(TabAction::Split),
            Command::ZoomIn => Action::Tab(TabAction::Zoom(None, Zoom::Step(1))),
            Command::ZoomOut => Action::Tab(TabAction::Zoom(None, Zoom::Step(-1))),
            Command::ZoomReset => Action::Tab(TabAction::Zoom(None, Zoom::Reset)),
            Command::Sidebar => Action::Shell(ShellAction::Sidebar),
            Command::Inspector => Action::Shell(ShellAction::Inspector),
        }
    }

    /// Touches d'édition d'un champ ouvert par un raccourci dont Ctrl est
    /// encore tenu ([`Browser::field_ctrl`]) : sans cela elles iraient aux
    /// fichiers, et Ctrl+V en collerait dans le dossier. Le champ s'ouvre tout
    /// sélectionné : le collage remplace son texte.
    fn held_field_key(
        &self,
        id: window::Id,
        browser: &Browser,
        key: &Key,
    ) -> Option<Task<Message>> {
        let (name, value): (_, &str) = match &browser.path_input {
            Some(path) => ("path", path),
            None if browser.show_search => ("search", &browser.search_input),
            None => return None,
        };
        let input: fn(String) -> NavAction = if name == "path" {
            NavAction::PathInput
        } else {
            NavAction::SearchInput
        };
        let Key::Character(c) = key else {
            return None;
        };
        let field = input_id(id, name);
        Some(match c.to_lowercase().as_str() {
            "a" => operation::select_all(field),
            "c" => iced::clipboard::write(value.to_string()),
            "v" => iced::clipboard::read()
                .and_then(move |text| {
                    let text = text.chars().filter(|c| !c.is_control()).collect();
                    Task::done(Message::Act(id, Action::Nav(input(text))))
                })
                .chain(operation::move_cursor_to_end(field)),
            _ => return None,
        })
    }

    fn key(
        &mut self,
        id: window::Id,
        key: Key,
        modifiers: Modifiers,
        captured: bool,
    ) -> Task<Message> {
        if self.archives.contains_key(&id) {
            // Échap ferme, sauf pris par un champ.
            return if key == Key::Named(Named::Escape) && !captured {
                window::close(id)
            } else {
                Task::none()
            };
        }
        if self.looks.contains_key(&id) {
            return match key {
                Key::Named(Named::Escape | Named::Space) => {
                    self.look_action(id, Action::Panel(PanelAction::Dismiss))
                }
                Key::Named(Named::ArrowLeft | Named::ArrowUp) => {
                    self.look_action(id, Action::Peek(PeekAction::LookStep(-1)))
                }
                Key::Named(Named::ArrowRight | Named::ArrowDown) => {
                    self.look_action(id, Action::Peek(PeekAction::LookStep(1)))
                }
                Key::Named(Named::F11) => {
                    self.look_action(id, Action::Peek(PeekAction::Fullscreen))
                }
                _ => {
                    let zoom = match self.settings.keymap.resolve(&key, modifiers) {
                        Some(Command::ZoomIn) => Zoom::Step(1),
                        Some(Command::ZoomOut) => Zoom::Step(-1),
                        Some(Command::ZoomReset) => Zoom::Reset,
                        _ => return Task::none(),
                    };
                    self.look_action(
                        id,
                        Action::Peek(PeekAction::Magnify(0, Magnify::Zoom(zoom))),
                    )
                }
            };
        }
        self.with_browser(id, |app, browser| {
            // Fenêtre de choix : Échap annule quand rien d'autre n'est ouvert.
            if key == Key::Named(Named::Escape)
                && browser.chooser.is_some()
                && browser.dialog.is_none()
                && browser.path_input.is_none()
                && !browser.show_search
                && browser.arrange.is_none()
                && !captured
            {
                return app.action(id, browser, Action::Chooser(ChooserAction::Cancel));
            }
            if key == Key::Named(Named::Escape) {
                return app.action(id, browser, Action::Panel(PanelAction::Dismiss));
            }
            // Barre d'adresse : Tab complète, les flèches choisissent parmi
            // les propositions (MLG-518).
            if browser.path_input.is_some() && !modifiers.control() && !modifiers.alt() {
                match key {
                    Key::Named(Named::Tab) if !modifiers.shift() => {
                        return app.action(id, browser, Action::Nav(NavAction::PathComplete(None)));
                    }
                    Key::Named(Named::ArrowDown) if !browser.path_completions.is_empty() => {
                        return app.action(id, browser, Action::Nav(NavAction::PathPick(1)));
                    }
                    Key::Named(Named::ArrowUp) if !browser.path_completions.is_empty() => {
                        return app.action(id, browser, Action::Nav(NavAction::PathPick(-1)));
                    }
                    _ => {}
                }
            }
            if captured {
                return Task::none();
            }
            if browser.field_ctrl
                && modifiers.control()
                && let Some(task) = app.held_field_key(id, browser, &key)
            {
                return task;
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
                        app.action(id, browser, Action::Panel(PanelAction::TourNext))
                    }
                    Key::Named(Named::ArrowLeft) => {
                        app.action(id, browser, Action::Panel(PanelAction::TourBack))
                    }
                    _ => Task::none(),
                };
            }
            if browser.dialog.is_some() {
                if key == Key::Named(Named::Enter)
                    && matches!(browser.dialog, Some(Dialog::Text { .. }))
                {
                    return app.action(id, browser, Action::Panel(PanelAction::SubmitForm));
                }
                // Entrée choisit le bouton mis en avant : « Conserver les deux ».
                if key == Key::Named(Named::Enter)
                    && matches!(browser.dialog, Some(Dialog::Transfer { .. }))
                {
                    return app.action(
                        id,
                        browser,
                        Action::File(FileAction::Transfer(Collision::KeepBoth)),
                    );
                }
                return Task::none();
            }
            // Raccourcis du jeu choisi (MLG-559), puis le déplacement.
            // Dans un dialogue Ouvrir ou Enregistrer, Entrée valide toujours,
            // même quand le jeu en fait « Renommer » (Finder, MLG-647).
            let validate = browser.chooser.is_some()
                && key == Key::Named(Named::Enter)
                && modifiers.is_empty();
            if let Some(command) = validate
                .then_some(Command::Open)
                .or_else(|| app.settings.keymap.resolve(&key, modifiers))
            {
                browser.field_ctrl =
                    modifiers.control() && matches!(command, Command::EditPath | Command::Search);
                let action = app.command_action(browser, command);
                return app.action(id, browser, action);
            }
            let shift = modifiers.shift();
            let action = if modifiers.control() && !modifiers.alt() {
                let pane = browser.pane();
                match key {
                    Key::Named(Named::Tab) => {
                        let len = pane.tabs.len();
                        Action::Tab(TabAction::Tab(
                            (pane.active + if shift { len - 1 } else { 1 }) % len,
                        ))
                    }
                    _ => return Task::none(),
                }
            } else if modifiers.alt() || modifiers.control() {
                return Task::none();
            } else {
                let mode = browser.tab().mode;
                let stride = if mode == Mode::Icons {
                    grid_columns(
                        browser.tab().slot().scroll.width,
                        app.sizes(browser.tab()).0,
                    ) as isize
                } else {
                    1
                };
                match key {
                    Key::Named(Named::ArrowUp) => {
                        Action::Pick(PickAction::MoveCursor(-stride, shift))
                    }
                    Key::Named(Named::ArrowDown) => {
                        Action::Pick(PickAction::MoveCursor(stride, shift))
                    }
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
                    Key::Named(Named::ArrowLeft) => Action::Pick(PickAction::MoveCursor(-1, shift)),
                    Key::Named(Named::ArrowRight) => Action::Pick(PickAction::MoveCursor(1, shift)),
                    Key::Named(Named::Home) => {
                        Action::Pick(PickAction::MoveCursor(isize::MIN, shift))
                    }
                    Key::Named(Named::End) => {
                        Action::Pick(PickAction::MoveCursor(isize::MAX, shift))
                    }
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
        Event::Keyboard(keyboard::Event::KeyPressed {
            key,
            modified_key,
            physical_key,
            modifiers,
            ..
        }) => Some(Message::Key {
            window: id,
            key: crate::keymap::pressed(key, modified_key, physical_key, modifiers),
            modifiers,
            captured: status == event::Status::Captured,
        }),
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
        move |(paths, keys, result)| Message::DesktopDrop {
            window: id,
            paths,
            keys,
            result,
        },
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
        Place::Recent => lang.get("Recent").into(),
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

/// Côté des vignettes d'une vue ; `icon_size` : celui des icônes de la
/// grille.
pub fn thumb_edge(mode: Mode, icon_size: f32) -> u32 {
    match mode {
        Mode::Gallery => THUMB_LARGE,
        Mode::Icons if icon_size > 64. => THUMB_LARGE,
        _ => THUMB_SMALL,
    }
}

pub const THUMB_SMALL: u32 = 128;
pub const THUMB_LARGE: u32 = 256;

/// Icônes de la liste à partir desquelles une image y montre sa vignette.
pub const ROW_THUMBNAILS: f32 = 32.;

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
    apps.default_for(&[crate::apps::mime_of(path, false)])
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

/// Les commandes de la palette qui répondent à `query` ; celles d'un plugin
/// coupé n'y sont pas (MLG-587).
pub fn palette_actions(
    lang: Lang,
    plugins: &crate::plugins::Plugins,
    query: &str,
) -> Vec<(&'static str, Action)> {
    let query = query.trim().to_lowercase();
    let actions = [
        ("Open in terminal", Action::File(FileAction::Terminal)),
        ("Open with…", Action::File(FileAction::OpenWithDialog)),
        (
            "Compress…",
            Action::Panel(PanelAction::Form(TextCommand::Compress)),
        ),
        ("Extract here", Action::File(FileAction::Extract)),
        ("New tab", Action::Tab(TabAction::NewTab)),
        ("New window", Action::Tab(TabAction::NewWindow)),
        (
            "Create folder",
            Action::Panel(PanelAction::Form(TextCommand::Folder)),
        ),
        (
            "Create file",
            Action::Panel(PanelAction::Form(TextCommand::File)),
        ),
        ("Refresh", Action::Nav(NavAction::Reload)),
        ("Show hidden files", Action::Nav(NavAction::Hidden)),
        ("Add to favorites", Action::Shell(ShellAction::AddFavorite)),
        ("Quick Look", Action::Peek(PeekAction::QuickLook)),
        ("Get Info", Action::Panel(PanelAction::Properties)),
        ("Edit path", Action::Nav(NavAction::EditPath)),
        ("Search", Action::Nav(NavAction::FocusSearch)),
        ("Split view", Action::Tab(TabAction::Split)),
        ("Operations", Action::Panel(PanelAction::Jobs)),
        ("Settings", Action::Panel(PanelAction::Settings)),
        ("Arrange blocks…", Action::Shell(ShellAction::Arrange(true))),
        ("Icons", Action::Tab(TabAction::Mode(Mode::Icons))),
        ("List", Action::Tab(TabAction::Mode(Mode::List))),
        ("Columns", Action::Tab(TabAction::Mode(Mode::Columns))),
        ("Gallery", Action::Tab(TabAction::Mode(Mode::Gallery))),
        ("Zoom in", Action::Tab(TabAction::Zoom(None, Zoom::Step(1)))),
        (
            "Zoom out",
            Action::Tab(TabAction::Zoom(None, Zoom::Step(-1))),
        ),
        (
            "Reset zoom",
            Action::Tab(TabAction::Zoom(None, Zoom::Reset)),
        ),
    ];
    let mut scored: Vec<_> = actions
        .into_iter()
        .filter(|(_, action)| {
            plugins.terminal || !matches!(action, Action::File(FileAction::Terminal))
        })
        .filter(|(_, action)| {
            plugins.archive
                || !matches!(
                    action,
                    Action::Panel(PanelAction::Form(TextCommand::Compress))
                        | Action::File(FileAction::Extract)
                )
        })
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

/// Inscrit des fichiers ouverts ou choisis dans la liste partagée des
/// fichiers récents (GTK, Qt/KDE), hors du fil de l'interface, sauf si
/// l'utilisateur a coupé l'historique (MLG-600).
pub(crate) fn remember_recent(paths: Vec<PathBuf>, (name, exec): (String, String)) {
    if paths.is_empty() || cfg!(test) {
        return;
    }
    std::thread::spawn(move || {
        let Some(data) = crate::fs::data_home() else {
            return;
        };
        if !hyprdesk_files::recent::remembered() {
            return;
        }
        for path in paths.iter().filter(|p| p.is_file()) {
            let mime = crate::apps::mime_of(path, false);
            if let Err(error) = hyprdesk_files::recent::record(&data, path, &mime, (&name, &exec)) {
                eprintln!("hyprfiles: recent files: {error}");
                return;
            }
        }
    });
}
