use crate::{
    config::{SavedTab, SavedWindow},
    fs::Cancel,
    model::{Entry, Kind, Mode, Place, Sort},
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
    /// Le disque a été parcouru (recherche).
    pub live: bool,
    /// Sélection d'avant le lasso en cours (Ctrl ou Maj : on y ajoute).
    pub lasso_base: Option<HashSet<PathBuf>>,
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
            live: false,
            lasso_base: None,
        }
    }

    pub fn current(&self) -> Option<&Entry> {
        self.cursor
            .and_then(|index| self.entries.get(index))
            .filter(|item| self.selected.contains(&item.path))
    }

    pub fn select(&mut self, index: usize, extend: bool, toggle: bool) {
        if index >= self.entries.len() {
            return;
        }
        // Règle commune avec le bureau hyprdesk (crate hyprdesk-files).
        hyprdesk_files::selection::click(
            &self.entries,
            |entry| entry.path.clone(),
            index,
            extend,
            toggle,
            &mut self.selected,
            &mut self.anchor,
        );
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

/// Les sommes de contrôle du fichier choisi (MLG-582) : le résultat, si un
/// calcul tourne, et la somme collée pour vérification.
#[derive(Debug, Clone, Default)]
pub struct Checksums {
    pub path: PathBuf,
    pub result: Option<Result<crate::checksum::Sums, String>>,
    pub busy: bool,
    pub expected: String,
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
    /// Tailles propres au dossier affiché ; sinon celles des Réglages.
    pub icon_size: Option<f32>,
    pub row_size: Option<f32>,
    /// Filtre par type de la vue : seuls les éléments de ce type restent
    /// affichés. Tombe quand on change de dossier.
    pub filter: Option<Kind>,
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
    pub checksums: Option<Checksums>,
    pub checksum_generation: u64,
    pub checksum_cancel: Option<Cancel>,
    /// Place libre et taille du volume du dossier affiché (MLG-585).
    pub free_space: Option<(PathBuf, u64, u64)>,
    pub thumbnail_generation: u64,
    pub thumbnail_cancel: Option<Cancel>,
    pub thumbnail_range: Range<usize>,
    pub film_scroll: Viewport,
    /// Image agrandie de la galerie.
    pub magnifier: crate::zoom::Magnifier,
}

impl Tab {
    pub fn new(id: u64, place: Place, mode: Mode) -> Self {
        Self {
            id,
            mode,
            sort: Sort::Name,
            descending: false,
            icon_size: None,
            row_size: None,
            filter: None,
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
            checksums: None,
            checksum_generation: 0,
            checksum_cancel: None,
            free_space: None,
            thumbnail_generation: 0,
            thumbnail_cancel: None,
            thumbnail_range: 0..0,
            film_scroll: Viewport::default(),
            magnifier: crate::zoom::Magnifier::default(),
        }
    }

    pub fn slot(&self) -> &Slot {
        &self.slots[self.active]
    }

    pub fn slot_mut(&mut self) -> &mut Slot {
        &mut self.slots[self.active]
    }

    /// Tailles des icônes et des lignes, `base` pour ce qui n'est pas propre
    /// au dossier.
    pub fn sizes(&self, (icon, row): (f32, f32)) -> (f32, f32) {
        (self.icon_size.unwrap_or(icon), self.row_size.unwrap_or(row))
    }

    pub fn place(&self) -> &Place {
        &self.slots.last().expect("tab has a root").place
    }

    pub fn navigate(&mut self, place: Place, record: bool) {
        if self.place() != &place {
            self.filter = None;
        }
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

    /// Rend l'aperçu et sa lecture, et abandonne celui qui se prépare.
    pub fn clear_preview(&mut self) {
        self.preview = None;
        self.magnifier = crate::zoom::Magnifier::default();
        self.player = None;
        if let Some(cancel) = self.preview_cancel.take() {
            cancel.store(true, Ordering::Relaxed);
        }
    }

    /// L'aperçu est une image, qui s'agrandit.
    pub fn magnifies(&self) -> bool {
        match &self.preview {
            Some((
                _,
                Ok(Preview::Image { .. } | Preview::Animation { .. } | Preview::Document { .. }),
            )) => true,
            Some((_, Ok(Preview::Media { image, .. }))) => {
                image.is_some() && self.player.as_ref().is_none_or(|p| p.frame.is_none())
            }
            _ => false,
        }
    }

    pub fn clear_previews(&mut self) {
        self.clear_preview();
        self.clear_occupancy();
        self.clear_checksums();
        self.thumbnail_range = 0..0;
    }

    /// Oublie les sommes de contrôle, et arrête leur calcul.
    pub fn clear_checksums(&mut self) {
        self.checksums = None;
        if let Some(cancel) = self.checksum_cancel.take() {
            cancel.store(true, Ordering::Relaxed);
        }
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
            self.checksum_cancel.take(),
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
    /// Menu contextuel, ouvert sous le pointeur (coordonnées de la fenêtre).
    Context {
        at: iced::Point,
        menu: Menu,
    },
    /// Mot de passe pour reprendre en administrateur une opération refusée.
    Admin(Admin),
    /// Archives chiffrées à extraire (MLG-586) : leur mot de passe, et si le
    /// précédent était faux.
    Unlock {
        archives: Vec<PathBuf>,
        password: crate::backend::Password,
        wrong: bool,
    },
    Jobs,
    Settings,
    Palette(String),
    Text {
        command: TextCommand,
        value: String,
    },
    /// « Ouvrir avec… » (MLG-564) : les éléments, leurs types, le filtre
    /// saisi et « Toujours utiliser pour ce type ».
    OpenWith {
        paths: Vec<PathBuf>,
        mimes: Vec<String>,
        filter: String,
        always: bool,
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
    /// Partitions et formatage (MLG-787).
    Disk(Box<hyprdesk_partitions::panneau::Panneau>),
    Tour(usize),
    Tags {
        value: String,
        common: Option<HashSet<String>>,
        rename: Option<String>,
    },
}

/// Ce que vise un menu contextuel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Menu {
    /// Les éléments sélectionnés.
    Items,
    /// Le dossier affiché (clic droit sur le fond).
    Folder,
    /// Un onglet.
    Tab(usize),
    /// L'en-tête de la vue Liste : les colonnes à montrer (MLG-577).
    Columns,
    /// Le bouton ⋯ de la barre d'outils, ou la touche Menu (MLG-583).
    Actions,
    /// Le bouton « Trier et filtrer » : tri et type montré.
    View,
    /// Un volume de la barre latérale (`Browser::volume_menu`, MLG-787).
    Volume,
}

/// Le volume que vise le menu contextuel de la barre latérale.
#[derive(Debug, Clone)]
pub struct VolumeMenu {
    pub label: String,
    /// Où il est monté.
    pub path: Option<PathBuf>,
    /// Connu d’UDisks2 : on le monte et on le démonte.
    pub id: Option<crate::udisks::VolumeId>,
    pub device: Option<PathBuf>,
    /// Système de fichiers.
    pub kind: String,
    pub size: u64,
    /// Lu à l’ouverture du menu.
    pub space: Option<hyprdesk_partitions::espace::Espace>,
}

#[derive(Debug, Clone)]
pub struct Admin {
    pub retry: crate::admin::Retry,
    pub password: crate::backend::Password,
    pub error: Option<String>,
    pub busy: bool,
}

#[derive(Debug, Clone, Copy)]
pub enum TextCommand {
    Folder,
    File,
    Rename,
    SaveSearch,
    /// Nom de l'archive des éléments choisis (MLG-564).
    Compress,
}

pub struct Browser {
    pub panes: Vec<Pane>,
    pub active: usize,
    pub size: Size,
    pub modifiers: iced::keyboard::Modifiers,
    /// Fraction de cran de molette pas encore faite (zoom).
    pub wheel: f32,
    pub dialog: Option<Dialog>,
    pub path_input: Option<String>,
    /// Dossiers qui complètent la barre d'adresse, et celui choisi aux
    /// flèches (MLG-518).
    pub path_completions: Vec<String>,
    pub path_pick: Option<usize>,
    pub search_input: String,
    pub show_search: bool,
    /// Ctrl n'a pas été relâché depuis que Ctrl+L ou Ctrl+F a ouvert un
    /// champ : né après l'appui, ce champ ignore que Ctrl est tenu et ne
    /// prend ni Ctrl+V ni Ctrl+A (MLG-621).
    pub field_ctrl: bool,
    pub status: Option<String>,
    pub quicklook: Option<window::Id>,
    pub sidebar_sections: [bool; 6],
    /// Le volume du menu contextuel ouvert.
    pub volume_menu: Option<VolumeMenu>,
    /// Dernier clic droit, où s'ouvre le menu contextuel.
    pub pointer: iced::Point,
    /// Dernier appui gauche, d'où part un glissé.
    pub press: iced::Point,
    /// Glisser-déposer en cours (ou possible : appui sur un élément).
    pub drag: Option<Drag>,
    /// Mode Disposition : les blocs se glissent (MLG-563).
    pub arrange: Option<crate::layout::Arrange>,
    /// Colonne de la liste redimensionnée par glissé (MLG-577).
    pub column_grab: Option<crate::columns::ColumnGrab>,
    /// Chiffrement du formulaire « Compresser » (MLG-586).
    pub secret: Secret,
    /// La fenêtre Informations : onglet, droits retouchés… (MLG-732).
    pub info: crate::info::Info,
    /// Fenêtre de choix du dialogue Ouvrir / Enregistrer (MLG-597).
    pub chooser: Option<Box<crate::chooser::Chooser>>,
}

/// Le chiffrement d'une archive à créer : case, mot de passe, confirmation.
#[derive(Debug, Clone, Default)]
pub struct Secret {
    pub encrypt: bool,
    pub password: crate::backend::Password,
    pub confirm: crate::backend::Password,
}

impl Secret {
    /// Ce qui manque pour chiffrer, ou `None` si tout y est.
    pub fn problem(&self) -> Option<&'static str> {
        if !self.encrypt {
            None
        } else if self.password.get().is_empty() {
            Some("Enter a password")
        } else if self.password.get() != self.confirm.get() {
            Some("The passwords do not match")
        } else {
            None
        }
    }

    /// Le mot de passe à poser, case cochée.
    pub fn password(&self) -> Option<crate::backend::Password> {
        (self.encrypt && !self.password.get().is_empty()).then(|| self.password.clone())
    }
}

/// Éléments glissés depuis la vue.
#[derive(Debug, Clone)]
pub struct Drag {
    pub paths: Vec<PathBuf>,
    pub origin: iced::Point,
    pub at: iced::Point,
    /// Le pointeur a assez bougé : c'est un glissé, plus un clic.
    pub active: bool,
    /// Appui simple sur un élément d'une sélection multiple : la sélection
    /// reste entière pour la glisser, et se réduit à lui si l'on relâche sans
    /// avoir glissé (onglet, vue, index).
    pub collapse: Option<(u64, usize, usize)>,
    /// Dossier survolé, qui recevrait le dépôt.
    pub target: Option<PathBuf>,
}

impl Drag {
    /// Distance avant qu'un appui devienne un glissé.
    pub const THRESHOLD: f32 = 6.;
}

impl Browser {
    pub fn new(pane: Pane, size: Size) -> Self {
        Self {
            panes: vec![pane],
            active: 0,
            size,
            modifiers: iced::keyboard::Modifiers::empty(),
            wheel: 0.,
            dialog: None,
            path_input: None,
            path_completions: Vec::new(),
            path_pick: None,
            search_input: String::new(),
            show_search: false,
            field_ctrl: false,
            status: None,
            quicklook: None,
            sidebar_sections: [true; 6],
            volume_menu: None,
            pointer: iced::Point::ORIGIN,
            press: iced::Point::ORIGIN,
            drag: None,
            arrange: None,
            column_grab: None,
            secret: Secret::default(),
            info: crate::info::Info::default(),
            chooser: None,
        }
    }

    /// Un geste suit le pointeur : la fenêtre publie alors ses mouvements
    /// (`pointer::Pointer::tracking`), sinon ils ne parviennent pas.
    pub fn tracks_pointer(&self) -> bool {
        self.drag.is_some()
            || self.column_grab.is_some()
            || self
                .arrange
                .as_ref()
                .is_some_and(|arrange| arrange.grab.is_some())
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
    pub magnifier: crate::zoom::Magnifier,
    pub turns: u8,
    pub full: bool,
    pub ctrl: bool,
}

/// Fenêtre d'archive (MLG-592) : le contenu d'une archive, ce qu'on en
/// extrait et où.
pub struct ArchiveView {
    pub path: PathBuf,
    /// Fenêtre d'où elle a été ouverte (« Afficher » y ouvre un onglet).
    pub browser: window::Id,
    pub state: ArchiveState,
    /// Dossiers dépliés (chemins dans l'archive).
    pub expanded: HashSet<String>,
    /// Cochés : un dossier coché emporte son contenu.
    pub selected: HashSet<String>,
    /// Dossier où extraire, tel que saisi.
    pub destination: String,
    pub password: crate::backend::Password,
    /// La liste ou une extraction a demandé un mot de passe.
    pub ask_password: bool,
    pub notice: Option<ArchiveNotice>,
    /// Lecture en cours : une réponse plus ancienne est écartée.
    pub generation: u64,
}

pub enum ArchiveState {
    Loading,
    Ready {
        tree: std::sync::Arc<crate::archive_content::Tree>,
        truncated: bool,
    },
    /// Noms chiffrés : la liste attend le mot de passe (`wrong` : celui
    /// donné ne l'ouvre pas).
    Locked {
        wrong: bool,
    },
    Failed(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ArchiveNotice {
    /// Extraction lancée vers ce dossier.
    Started(PathBuf),
    Done(PathBuf),
    Failed(String),
}

/// Gestes de la barre du dialogue Ouvrir / Enregistrer (MLG-597).
#[derive(Debug, Clone)]
pub enum ChooserAction {
    Name(String),
    Filter(usize),
    /// Option de l'application : identifiant, valeur.
    Choice(String, String),
    /// Le bouton de validation.
    Accept,
    /// Entrée dans le champ du nom.
    Submit,
    Cancel,
    /// Remplacer les fichiers qui existent (oui), ou revenir (non).
    Replace(bool),
}

/// Gestes de la fenêtre d'archive.
#[derive(Debug, Clone)]
pub enum ArchiveAction {
    /// Déplier ou replier un dossier.
    Toggle(String),
    /// Cocher ou décocher un élément.
    Check(String, bool),
    /// Tout cocher, ou rien.
    All(bool),
    Destination(String),
    /// « Choisir… » : le portail de choix de dossier.
    Choose,
    Chosen(Result<Option<PathBuf>, String>),
    Password(crate::backend::Password),
    /// Relire la liste avec le mot de passe saisi.
    Unlock,
    /// Extraire : la sélection (`true`) ou tout.
    Extract(bool),
    /// Ouvrir ce dossier dans HyprFiles.
    Reveal(PathBuf),
}

#[derive(Debug, Clone)]
pub enum Route {
    Local(PathBuf),
    Trash,
    Recent,
    Search(PathBuf, String, crate::plugins::SearchBackend),
}

impl From<Route> for Place {
    fn from(route: Route) -> Self {
        match route {
            Route::Local(path) => Self::Local(path),
            Route::Trash => Self::Trash,
            Route::Recent => Self::Recent,
            Route::Search(root, query, backend) => Self::Search {
                root,
                query,
                backend,
            },
        }
    }
}

/// Ce que l'on demande à une fenêtre, rangé par domaine (MLG-569).
#[derive(Debug, Clone)]
pub enum Action {
    Nav(NavAction),
    Tab(TabAction),
    Pick(PickAction),
    Shell(ShellAction),
    Service(ServiceAction),
    Net(NetAction),
    Panel(PanelAction),
    Tag(TagAction),
    Pref(PrefAction),
    File(FileAction),
    Peek(PeekAction),
    /// Fenêtre d'archive (MLG-592).
    Archive(ArchiveAction),
    Chooser(ChooserAction),
    Disk(DiskAction),
}

/// Volumes de la barre latérale (MLG-787).
#[derive(Debug, Clone)]
pub enum DiskAction {
    /// Clic droit sur un volume.
    Menu(VolumeMenu),
    /// Le panneau des partitions, avec un formulaire ouvert ou non.
    Panel(
        hyprdesk_partitions::panneau::Cible,
        Option<hyprdesk_partitions::panneau::Formulaire>,
    ),
    /// Ce qui prend la place, dans HyprDisk.
    Analyze(PathBuf),
}

/// Navigation, barre d'adresse et recherche.
#[derive(Debug, Clone)]
pub enum NavAction {
    Navigate(Route),
    /// Ouvre le dossier qui contient ce chemin, le chemin sélectionné
    /// (segments du chemin des Informations, MLG-579).
    Reveal(PathBuf),
    Back,
    Forward,
    Parent,
    Reload,
    Hidden,
    EditPath,
    PathInput(String),
    /// Tab, ou clic sur une proposition (son rang) : la saisie complétée.
    PathComplete(Option<usize>),
    /// Flèche haut ou bas dans les propositions.
    PathPick(isize),
    SubmitPath,
    FocusSearch,
    SearchInput(String),
    SubmitSearch,
    SaveSearch,
    RemoveSearch(usize),
    OpenVolume(crate::udisks::VolumeId),
    UnmountVolume(crate::udisks::VolumeId),
}

/// Onglets, volets, mode et tri de la vue.
#[derive(Debug, Clone)]
pub enum TabAction {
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
    /// Zoom de la vue d'un panneau (`None` : l'actif).
    Zoom(Option<usize>, crate::zoom::Zoom),
    Split,
    Sort(Sort),
    /// Filtre par type de la vue (`None` : tous les types).
    Filter(Option<Kind>),
    /// Oublier la vue retenue pour ce dossier.
    ForgetView,
    /// Le bouton « Trier et filtrer » de la barre d'outils.
    ViewMenu,
    /// Appui sur la poignée d'une colonne de la liste (MLG-577).
    ColumnGrab(crate::columns::Column),
    /// Double-clic sur la poignée : largeur d'origine.
    ColumnWidthReset(crate::columns::Column),
    /// Montrer ou masquer une colonne de la liste.
    ToggleColumn(crate::columns::Column),
    /// Colonnes d'origine : choix, ordre et largeurs.
    ResetColumns,
    /// Clic droit sur l'en-tête de la liste : le choix des colonnes.
    ColumnsMenu,
}

/// Sélection : clics, curseur, lasso, ouverture des éléments choisis.
#[derive(Debug, Clone)]
pub enum PickAction {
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
    /// Rectangle de sélection sur la vue `slot` d'un onglet ; `done` au
    /// relâchement.
    Lasso {
        tab: u64,
        slot: usize,
        area: iced::Rectangle,
        done: bool,
    },
    /// Clic sur le fond d'une vue : la sélection se vide.
    BackgroundClick(u64),
    /// Clic droit sur le fond d'un panneau : menu contextuel du dossier.
    BackgroundMenu(usize),
}

/// Habillage de la fenêtre : barre latérale, inspecteur, mode Disposition, favoris.
#[derive(Debug, Clone)]
pub enum ShellAction {
    Sidebar,
    Inspector,
    Section(usize),
    AddFavorite,
    RemoveFavorite(PathBuf),
    Actions,
    /// Entrer dans le mode Disposition, ou en sortir (MLG-563).
    Arrange(bool),
    /// Appui sur un bloc ou une section en mode Disposition.
    ArrangeGrab(crate::layout::Piece),
    /// Emplacement survolé pendant le glissé, puis quitté.
    ArrangeHover(crate::layout::Spot),
    ArrangeLeave(crate::layout::Spot),
    /// Dépôt sur un emplacement.
    ArrangeDrop(crate::layout::Spot),
    /// Disposition d'origine.
    ArrangeReset,
}

/// Extensions, recherche indexée et sauvegardes.
#[derive(Debug, Clone)]
pub enum ServiceAction {
    Plugins,
    IndexEnabled(bool),
    BackupEnabled(bool),
    ChecksumEnabled(bool),
    ArchiveEnabled(bool),
    /// Plugin Terminal (MLG-593) : allumé, terminal choisi, commande saisie.
    TerminalEnabled(bool),
    TerminalChoice(crate::terminal::ChoiceKind),
    TerminalCommand(String),
    OpenBackup,
    AddToBackup,
    TimeMachine,
    ChooseBackupDate(usize),
    RestoreBackupVersion,
    RemoveFromBackup(PathBuf),
    SearchBackend(crate::plugins::SearchBackend),
}

/// Connexions réseau.
#[derive(Debug, Clone)]
pub enum NetAction {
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
}

/// Dialogues : réglages, visite, palette, propriétés, formulaires, Échap.
#[derive(Debug, Clone)]
pub enum PanelAction {
    Settings,
    Tour,
    TourNext,
    TourBack,
    TourFinish,
    Jobs,
    Palette,
    PaletteInput(String),
    PaletteSubmit,
    Properties,
    /// Gestes des onglets de la fenêtre Informations (MLG-732).
    Info(InfoAction),
    Form(TextCommand),
    FormInput(String),
    SubmitForm,
    Dismiss,
}

/// Fenêtre Informations en onglets (MLG-732).
#[derive(Debug, Clone)]
pub enum InfoAction {
    Page(crate::info::Page),
    /// Bascule un bit des droits retouchés (0o400…0o001).
    Toggle(u32),
    Recursive(bool),
    ResetMode,
    ApplyMode,
    /// Compression propre aux éléments : un algorithme, `"none"`, ou
    /// `None` pour suivre le volume.
    Compression(Option<&'static str>),
    Recompress,
    AddToBackup,
    RemoveFromBackup(PathBuf),
}

/// Étiquettes.
#[derive(Debug, Clone)]
pub enum TagAction {
    Tags,
    TagInput(String),
    SaveTag,
    ToggleTag(String),
    RemoveTag(String),
    RenameTag(String),
}

/// Réglages d'apparence et de comportement.
#[derive(Debug, Clone)]
pub enum PrefAction {
    Appearance(crate::config::Appearance),
    /// Profil de comportement (MLG-647).
    Behavior(crate::behavior::Profile),
    /// Profil « Comme le bureau » (MLG-648).
    BehaviorDesktop,
    /// Rend les préréglages du profil en vigueur.
    BehaviorReset,
    DefaultMode(Mode),
    Keymap(crate::keymap::Keymap),
    IconSize(f32),
    RowSize(f32),
    TextSize(f32),
    SidebarWidth(f32),
    InspectorWidth(f32),
    RestoreSession(bool),
    /// Garder la vue de chaque dossier, et oublier celles gardées.
    RememberViews(bool),
    ForgetViews,
    /// Double clic sur une image ou une vidéo : le Coup d'œil (MLG-595).
    PreviewHex(bool),
}

/// Opérations sur les fichiers : dépôts, presse-papiers, corbeille, archives, reprise en administrateur.
#[derive(Debug, Clone)]
pub enum FileAction {
    /// Ouvrir la sélection avec cette application (identifiant `.desktop`,
    /// MLG-564).
    OpenWith(String),
    /// La liste complète des applications.
    OpenWithDialog,
    OpenWithFilter(String),
    OpenWithAlways(bool),
    /// Format choisi sous le nom de l'archive.
    ArchiveFormat(&'static str),
    /// « Chiffrer avec un mot de passe » (MLG-586) ; .zip ou .7z seulement.
    ArchiveEncrypt(bool),
    ArchivePassword(crate::backend::Password),
    ArchiveConfirm(crate::backend::Password),
    /// Mot de passe d'une archive chiffrée à extraire, et sa validation.
    UnlockPassword(crate::backend::Password),
    SubmitUnlock,
    /// Extraire les archives choisies dans leur dossier.
    Extract,
    /// Dépôt des éléments glissés dans un dossier.
    DropOn(PathBuf),
    /// Dépôt sur le fond d'un panneau : dans son dossier.
    DropOnPane(usize),
    /// Dépôt sur la corbeille.
    DropTrash,
    /// Dossier survolé pendant un glissé, puis quitté.
    DropHover(PathBuf),
    DropLeave(PathBuf),
    AdminPassword(crate::backend::Password),
    SubmitAdmin,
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
    /// Refaire ce qu'Annuler vient de défaire (MLG-602).
    Redo,
    /// Suspendre (`true`) ou reprendre une opération.
    PauseJob(u64, bool),
    StopJob(u64),
}

/// Agrandir une image, et la déplacer au glissé (MLG-605) : appui,
/// mouvement du pointeur (position sur l'image), relâchement ou sortie.
#[derive(Debug, Clone)]
pub enum Magnify {
    Zoom(crate::zoom::Zoom),
    Grab,
    Move(iced::Point),
    Release,
    Scrolled(iced::widget::scrollable::Viewport),
}

/// Aperçu et Coup d'œil.
#[derive(Debug, Clone)]
pub enum PeekAction {
    /// Lire ou mettre en pause le son ou la vidéo de l'aperçu.
    Play,
    /// Ouvrir la fenêtre de cette archive, depuis son aperçu (MLG-592).
    OpenArchive(PathBuf),
    QuickLook,
    /// L'image de l'aperçu de cet onglet : agrandie, déplacée.
    Magnify(u64, Magnify),
    /// Recalcule l'occupation du dossier choisi.
    RefreshOccupancy,
    /// Calcule les sommes de contrôle du fichier choisi (MLG-582).
    Checksum,
    /// La somme collée à vérifier ; une somme valide lance le calcul.
    ChecksumExpected(String),
    /// Copie une somme dans le presse-papiers.
    CopyChecksum(String),
    Rotate,
    Fullscreen,
    LookStep(isize),
    PreviewPage(i32),
}

#[derive(Debug)]
pub struct Job {
    pub id: u64,
    pub total: usize,
    pub progress: crate::operations::Progress,
    pub cancel: Cancel,
    pub outcome: Option<Outcome>,
    pub operation: Operation,
    /// Reprise en administrateur : jouée par sudo, hors de la file.
    pub privileged: bool,
    pub pace: crate::pace::Pace,
}

impl Job {
    pub fn new(id: u64, operation: Operation, privileged: bool) -> Self {
        Self {
            id,
            total: operation.len(),
            progress: Default::default(),
            cancel: Cancel::default(),
            outcome: None,
            operation,
            privileged,
            pace: Default::default(),
        }
    }

    pub fn advance(&mut self, progress: crate::operations::Progress) {
        self.progress = progress;
        // Le dernier relevé d'une opération suspendue arrive après coup.
        if !self.cancel.paused() {
            self.pace.record(std::time::Instant::now(), progress);
        }
    }

    pub fn pause(&mut self, on: bool) {
        self.cancel.pause(on);
        self.pace.hold();
    }

    /// Arrêt demandé, pas encore constaté.
    pub fn stopping(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }

    /// La fin d'un déplacement (écriture, suppression de la source) ne se
    /// suspend plus.
    pub fn pausable(&self) -> bool {
        self.operation.pausable() && self.progress.phase != crate::operations::Phase::Finish
    }

    /// Part faite, de 0 à 1 : en octets quand l'opération copie (et
    /// compare), sinon en éléments.
    pub fn ratio(&self) -> f32 {
        let progress = self.progress;
        let ratio = progress
            .share()
            .unwrap_or_else(|| progress.items as f64 / self.total.max(1) as f64);
        ratio.clamp(0., 1.) as f32
    }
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

/// Pas des lignes de la liste : le texte, ou l'icône si elle est plus haute.
pub fn list_pitch(icon_size: f32, text_size: f32) -> f32 {
    (text_size + 19.).max(icon_size + 10.)
}

/// Marges du contenu défilant : grille (x, y), liste (x, y). Les vues
/// (`ui::grid`, `ui::list`) les posent, le lasso les retranche.
pub const GRID_PADDING: (f32, f32) = (9., 4.);
pub const LIST_PADDING: (f32, f32) = (5., 2.);

/// Disposition d'une vue, pour retrouver les éléments sous un rectangle.
#[derive(Debug, Clone, Copy)]
pub enum Layout {
    Grid { icon_size: f32, text_size: f32 },
    List { icon_size: f32, text_size: f32 },
}

/// Éléments que touche un rectangle de sélection (coordonnées du contenu
/// défilant, marges comprises), dans l'ordre.
pub fn lasso_hits(layout: Layout, len: usize, width: f32, area: iced::Rectangle) -> Vec<usize> {
    // Bandes [début, fin) de pas `pitch` après `offset`, touchées par
    // [from, to] : la première et la dernière, bornées à `count`.
    let span = |from: f32, to: f32, offset: f32, pitch: f32, count: usize| {
        let first = ((from - offset) / pitch).floor().max(0.) as usize;
        let last = ((to - offset) / pitch).ceil() as isize - 1;
        if count == 0 || last < 0 || first >= count || (to - offset) <= 0. {
            return None;
        }
        Some(first..=(last as usize).min(count - 1))
    };
    let bottom = area.y + area.height;
    match layout {
        Layout::Grid {
            icon_size,
            text_size,
        } => {
            let pitch = grid_pitch(icon_size, text_size);
            let columns = grid_columns(width, icon_size);
            let cell = ((width - 2. * GRID_PADDING.0) / columns as f32).max(1.);
            let rows = len.div_ceil(columns);
            let Some(rows) = span(area.y, bottom, GRID_PADDING.1, pitch, rows) else {
                return Vec::new();
            };
            // La carte d'un élément est serrée sur son contenu, centrée dans
            // sa case : l'espace entre deux icônes n'en fait pas partie.
            let card = (icon_size + 40.).min(cell);
            let right = area.x + area.width;
            let cols: Vec<usize> = (0..columns)
                .filter(|col| {
                    let left = GRID_PADDING.0 + *col as f32 * cell + (cell - card) / 2.;
                    area.x < left + card && right > left
                })
                .collect();
            rows.flat_map(|row| cols.iter().map(move |col| row * columns + col))
                .filter(|index| *index < len)
                .collect()
        }
        Layout::List {
            icon_size,
            text_size,
        } => {
            let pitch = list_pitch(icon_size, text_size);
            span(area.y, bottom, LIST_PADDING.1, pitch, len)
                .map(Iterator::collect)
                .unwrap_or_default()
        }
    }
}

pub const FILM_PITCH: f32 = 99.;
