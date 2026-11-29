use crate::{
    config::{SavedTab, SavedWindow},
    fs::Cancel,
    model::{Entry, Mode, Place, Sort},
    operations::{Operation, Outcome},
    preview::Preview,
};
use iced::{Size, window};
use std::{
    collections::HashSet,
    ops::Range,
    path::{Path, PathBuf},
    sync::atomic::Ordering,
};

#[derive(Default)]
pub struct Viewport {
    pub offset: f32,
    pub width: f32,
    pub height: f32,
}

pub fn visible(len: usize, pitch: f32, offset: f32, extent: f32) -> Range<usize> {
    let first = (offset.max(0.) / pitch) as usize;
    let start = first.saturating_sub(3).min(len);
    let end = (first
        .saturating_add((extent.max(1.) / pitch).ceil() as usize)
        .saturating_add(5))
    .min(len);
    start..end
}

pub struct Slot {
    pub place: Place,
    pub entries: Vec<Entry>,
    pub scroll: Viewport,
    pub selected: HashSet<PathBuf>,
    pub cursor: Option<usize>,
    pub anchor: Option<usize>,
    pub generation: u64,
    pub cancel: Option<Cancel>,
    pub error: Option<String>,
    pub partial: bool,
}

impl Slot {
    pub fn new(place: Place) -> Self {
        Self {
            place,
            entries: vec![],
            scroll: Viewport::default(),
            selected: HashSet::new(),
            cursor: None,
            anchor: None,
            generation: 0,
            cancel: None,
            error: None,
            partial: false,
        }
    }

    pub fn current(&self) -> Option<&Entry> {
        self.cursor
            .and_then(|index| self.entries.get(index))
            .filter(|item| self.selected.contains(&item.path))
    }

    pub fn select(&mut self, index: usize, extend: bool, toggle: bool) {
        let Some(entry) = self.entries.get(index) else {
            return;
        };
        if extend {
            if !toggle {
                self.selected.clear();
            }
            let anchor = self.anchor.unwrap_or(index).min(self.entries.len() - 1);
            self.selected.extend(
                self.entries[index.min(anchor)..=index.max(anchor)]
                    .iter()
                    .map(|item| item.path.clone()),
            );
        } else if toggle {
            if !self.selected.remove(&entry.path) {
                self.selected.insert(entry.path.clone());
            }
            self.anchor = Some(index);
        } else {
            self.selected.clear();
            self.selected.insert(entry.path.clone());
            self.anchor = Some(index);
        }
        self.cursor = Some(index);
    }
}

impl Drop for Slot {
    fn drop(&mut self) {
        if let Some(cancel) = self.cancel.take() {
            cancel.store(true, Ordering::Relaxed);
        }
    }
}

/// L'occupation d'un dossier : le dernier résultat, et si un calcul tourne.
#[derive(Debug, Clone)]
pub struct Occupied {
    pub path: PathBuf,
    pub result: Option<Result<crate::occupancy::Occupancy, crate::occupancy::Failure>>,
    pub busy: bool,
}

pub struct Tab {
    pub id: u64,
    pub mode: Mode,
    pub sort: Sort,
    pub descending: bool,
    pub slots: Vec<Slot>,
    pub active: usize,
    pub back: Vec<Place>,
    pub forward: Vec<Place>,
    pub reveal: Option<PathBuf>,
    pub preview: Option<(PathBuf, Result<Preview, String>)>,
    pub preview_generation: u64,
    pub preview_page: u32,
    pub preview_cancel: Option<Cancel>,
    /// Lecture du son ou de la vidéo de l'aperçu (MLG-463).
    pub player: Option<crate::player::Player>,
    /// Occupation du dossier choisi, demandée à hyprdesk.
    pub occupancy: Option<Occupied>,
    pub occupancy_generation: u64,
    pub occupancy_cancel: Option<Cancel>,
    pub thumbnail_generation: u64,
    pub thumbnail_cancel: Option<Cancel>,
    pub thumbnail_range: Range<usize>,
    pub film_scroll: Viewport,
}

impl Tab {
    pub fn new(id: u64, place: Place, mode: Mode) -> Self {
        Self {
            id,
            mode,
            sort: Sort::Name,
            descending: false,
            slots: vec![Slot::new(place)],
            active: 0,
            back: vec![],
            forward: vec![],
            reveal: None,
            preview: None,
            preview_generation: 0,
            preview_page: 1,
            preview_cancel: None,
            player: None,
            occupancy: None,
            occupancy_generation: 0,
            occupancy_cancel: None,
            thumbnail_generation: 0,
            thumbnail_cancel: None,
            thumbnail_range: 0..0,
            film_scroll: Viewport::default(),
        }
    }

    pub fn slot(&self) -> &Slot {
        &self.slots[self.active]
    }

    pub fn slot_mut(&mut self) -> &mut Slot {
        &mut self.slots[self.active]
    }

    pub fn place(&self) -> &Place {
        &self.slots.last().expect("tab has a root").place
    }

    pub fn navigate(&mut self, place: Place, record: bool) {
        if record && self.place() != &place {
            self.back.push(self.place().clone());
            if self.back.len() > 128 {
                self.back.remove(0);
            }
            self.forward.clear();
        }
        self.slots.clear();
        self.slots.push(Slot::new(place));
        self.active = 0;
        self.reveal = None;
        self.film_scroll = Viewport::default();
        self.preview_page = 1;
        self.clear_previews();
    }

    pub fn clear_previews(&mut self) {
        self.preview = None;
        self.player = None;
        if let Some(cancel) = self.preview_cancel.take() {
            cancel.store(true, Ordering::Relaxed);
        }
        self.clear_occupancy();
        self.thumbnail_range = 0..0;
    }

    pub fn clear_occupancy(&mut self) {
        self.occupancy = None;
        if let Some(cancel) = self.occupancy_cancel.take() {
            cancel.store(true, Ordering::Relaxed);
        }
    }

    pub fn saved(&self, fallback: &Path) -> SavedTab {
        let root = self
            .place()
            .root()
            .filter(|path| !crate::network::is_network_path(path))
            .unwrap_or(fallback);
        SavedTab::new(root, self.mode)
    }
}

impl Drop for Tab {
    fn drop(&mut self) {
        for cancel in [
            self.preview_cancel.take(),
            self.thumbnail_cancel.take(),
            self.occupancy_cancel.take(),
        ]
        .into_iter()
        .flatten()
        {
            cancel.store(true, Ordering::Relaxed);
        }
    }
}

pub struct Pane {
    pub tabs: Vec<Tab>,
    pub active: usize,
    pub closed: Vec<(Place, Mode)>,
}

impl Pane {
    pub fn new(tabs: Vec<Tab>, active: usize) -> Self {
        Self {
            tabs,
            active,
            closed: Vec::new(),
        }
    }

    pub fn tab(&self) -> &Tab {
        &self.tabs[self.active]
    }

    pub fn tab_mut(&mut self) -> &mut Tab {
        &mut self.tabs[self.active]
    }
}

pub enum Dialog {
    Actions,
    Context,
    Jobs,
    Settings,
    Palette(String),
    Text {
        command: TextCommand,
        value: String,
    },
    Transfer {
        sources: Vec<PathBuf>,
        destination: PathBuf,
        cut: bool,
    },
    Purge(Vec<trash::TrashItem>),
    EmptyTrash {
        request: u64,
        items: Option<Vec<crate::operations::TrashSnapshotItem>>,
    },
    Erase(Vec<PathBuf>),
    Properties,
    Plugins,
    Backup,
    TimeMachine(crate::backup::Timeline),
    Connect(crate::network::NetworkForm),
    Tour(usize),
    Tags {
        value: String,
        common: Option<HashSet<String>>,
        rename: Option<String>,
    },
}

#[derive(Debug, Clone, Copy)]
pub enum TextCommand {
    Folder,
    File,
    Rename,
    SaveSearch,
}

pub struct Browser {
    pub panes: Vec<Pane>,
    pub active: usize,
    pub size: Size,
    pub modifiers: iced::keyboard::Modifiers,
    pub dialog: Option<Dialog>,
    pub path_input: Option<String>,
    pub search_input: String,
    pub show_search: bool,
    pub status: Option<String>,
    pub quicklook: Option<window::Id>,
    pub sidebar_sections: [bool; 6],
}

impl Browser {
    pub fn new(pane: Pane, size: Size) -> Self {
        Self {
            panes: vec![pane],
            active: 0,
            size,
            modifiers: iced::keyboard::Modifiers::empty(),
            dialog: None,
            path_input: None,
            search_input: String::new(),
            show_search: false,
            status: None,
            quicklook: None,
            sidebar_sections: [true; 6],
        }
    }

    pub fn pane(&self) -> &Pane {
        &self.panes[self.active]
    }

    pub fn pane_mut(&mut self) -> &mut Pane {
        &mut self.panes[self.active]
    }

    pub fn tab(&self) -> &Tab {
        self.pane().tab()
    }

    pub fn tab_mut(&mut self) -> &mut Tab {
        self.pane_mut().tab_mut()
    }

    pub fn find(&mut self, tab: u64) -> Option<&mut Tab> {
        self.panes
            .iter_mut()
            .flat_map(|p| p.tabs.iter_mut())
            .find(|t| t.id == tab)
    }

    pub fn is_active(&self, tab: u64) -> bool {
        self.panes.iter().any(|pane| pane.tab().id == tab)
    }

    pub fn saved(&self, home: &Path) -> SavedWindow {
        SavedWindow {
            tabs: self.pane().tabs.iter().map(|tab| tab.saved(home)).collect(),
            active: self.pane().active,
        }
    }

    pub fn primary_path(&self, home: &Path) -> PathBuf {
        self.tab().place().root().unwrap_or(home).to_owned()
    }
}

pub struct Look {
    pub browser: window::Id,
    pub zoom: f32,
    pub turns: u8,
    pub full: bool,
}

#[derive(Debug, Clone)]
pub enum Route {
    Local(PathBuf),
    Trash,
    Search(PathBuf, String, crate::plugins::SearchBackend),
}

impl From<Route> for Place {
    fn from(route: Route) -> Self {
        match route {
            Route::Local(path) => Self::Local(path),
            Route::Trash => Self::Trash,
            Route::Search(root, query, backend) => Self::Search {
                root,
                query,
                backend,
            },
        }
    }
}

#[derive(Debug, Clone)]
pub enum Action {
    Navigate(Route),
    Back,
    Forward,
    Parent,
    Reload,
    Hidden,
    NewTab,
    NewWindow,
    Tab(usize),
    TabMenu(usize),
    CloseTab(usize),
    ReopenTab,
    DuplicateTab,
    DetachTab,
    Pane(usize),
    Mode(Mode),
    Split,
    Sort(Sort),
    SelectAll,
    ClearSelection,
    Entry {
        tab: u64,
        slot: usize,
        index: usize,
        path: PathBuf,
        open: bool,
        menu: bool,
    },
    MoveCursor(isize, bool),
    OpenSelected,
    OpenSelectedTab,
    OpenSelectedWindow,
    EditPath,
    PathInput(String),
    SubmitPath,
    FocusSearch,
    SearchInput(String),
    SubmitSearch,
    SaveSearch,
    RemoveSearch(usize),
    Sidebar,
    Inspector,
    Section(usize),
    OpenVolume(crate::udisks::VolumeId),
    UnmountVolume(crate::udisks::VolumeId),
    AddFavorite,
    RemoveFavorite(PathBuf),
    Actions,
    Settings,
    Plugins,
    IndexEnabled(bool),
    BackupEnabled(bool),
    OpenBackup,
    AddToBackup,
    TimeMachine,
    ChooseBackupDate(usize),
    RestoreBackupVersion,
    RemoveFromBackup(PathBuf),
    SearchBackend(crate::plugins::SearchBackend),
    NetworkEnabled(crate::plugins::Protocol, bool),
    Connect(crate::plugins::Protocol),
    OpenSavedConnection(String),
    ForgetConnection(String),
    RememberConnection(bool),
    ConnectAddress(String),
    ConnectPassword(crate::backend::Password),
    ConnectDomain(String),
    ConnectGuest(bool),
    SubmitConnection,
    ConnectShare(String),
    Disconnect(String),
    CancelConnection,
    Tour,
    TourNext,
    TourBack,
    TourFinish,
    Jobs,
    Palette,
    PaletteInput(String),
    PaletteSubmit,
    Properties,
    Tags,
    TagInput(String),
    SaveTag,
    ToggleTag(String),
    RemoveTag(String),
    RenameTag(String),
    Appearance(crate::config::Appearance),
    DefaultMode(Mode),
    IconSize(f32),
    TextSize(f32),
    SidebarWidth(f32),
    InspectorWidth(f32),
    RestoreSession(bool),
    /// Lire ou mettre en pause le son ou la vidéo de l'aperçu.
    Play,
    PreviewHex(bool),
    Form(TextCommand),
    FormInput(String),
    SubmitForm,
    Dismiss,
    Copy(bool),
    Paste,
    Duplicate,
    OtherPane(bool),
    CopyPath,
    Link(bool),
    Terminal,
    Trash,
    Restore,
    Purge,
    EmptyTrash,
    ConfirmPurge,
    Erase,
    Transfer(crate::operations::Collision),
    Undo,
    CancelJob,
    QuickLook,
    Zoom(f32),
    /// Recalcule l'occupation du dossier choisi.
    RefreshOccupancy,
    Rotate,
    Fullscreen,
    LookStep(isize),
    PreviewPage(i32),
}

#[derive(Debug)]
pub struct Job {
    pub id: u64,
    pub total: usize,
    pub progress: usize,
    pub cancel: Cancel,
    pub outcome: Option<Outcome>,
    pub operation: Operation,
}

pub struct Clipboard {
    pub paths: Vec<PathBuf>,
    pub cut: bool,
}

pub fn grid_columns(width: f32, icon_size: f32) -> usize {
    ((width - 22.).max(1.) / (icon_size + 65.)).floor().max(1.) as usize
}

pub fn grid_entries(
    len: usize,
    columns: usize,
    pitch: f32,
    offset: f32,
    extent: f32,
) -> Range<usize> {
    let rows = visible(len.div_ceil(columns), pitch, offset, extent);
    (rows.start * columns).min(len)..(rows.end * columns).min(len)
}

pub fn grid_pitch(icon_size: f32, text_size: f32) -> f32 {
    icon_size + text_size + 42.
}

pub fn list_pitch(size: f32) -> f32 {
    size + 19.
}

pub const FILM_PITCH: f32 = 99.;
