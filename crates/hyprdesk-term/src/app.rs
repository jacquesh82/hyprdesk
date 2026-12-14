//! L'application (MLG-452) : un serveur, ses fenêtres, leurs onglets, leurs
//! panneaux. Les terminaux sont rangés à part (`terms`) ; un onglet ne tient
//! que leurs numéros, ce qui permet de le déplacer d'une fenêtre à l'autre.

use crate::complete::{self, Item, Query};
use crate::dock::{self, Drop};
use crate::history::{self, History};
use crate::hypr;
#[cfg(unix)]
use crate::ipc::{self, Server};
use crate::options::Options;
use crate::request::Request;
use crate::shortcuts::Action;
use crate::term::{self, Effect, Term, TermId};
use hyprdesk_theme_client::{Palette, ThemeClient};
use hyprterm_view::{Appearance, Context, GridSize};
use hyprterm_vt::Screen;
use hyprterm_vt::colors::{Dynamic, default_color_table};
use iced::futures::{SinkExt, Stream};
use iced::widget::pane_grid::{self, Axis, Pane};
use iced::{Color, Element, Point, Size, Subscription, Task, Theme, event, stream, window};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
#[cfg(unix)]
use std::sync::Arc;
use std::time::{Duration, Instant};

pub const APP_ID: &str = "io.github.jacquesh82.HyprTerm";

/// Police par défaut de HyprTerm, embarquée dans le binaire.
pub const DEFAULT_FONT: &str = "Mindlog Terminal";

/// Taille du texte de départ (12 pt à 96 ppp, comme kitty).
const DEFAULT_SIZE: f32 = 16.0;

/// Hauteur de la barre des onglets (barre de titre).
pub const BAR_HEIGHT: f32 = 36.0;

/// Espace entre deux panneaux.
pub const PANE_SPACING: f32 = 2.0;

fn default_appearance() -> Appearance {
    Appearance {
        font: iced::Font::with_name(DEFAULT_FONT),
        size: DEFAULT_SIZE,
        ..Appearance::default()
    }
}

/// Couleurs de l'interface autour des terminaux (barre, menus), tirées du
/// thème du bureau.
#[derive(Debug, Clone, Copy)]
pub struct Chrome {
    pub bar: Color,
    pub tab_active: Color,
    pub hover: Color,
    pub fg: Color,
    pub muted: Color,
    pub accent: Color,
    pub accent_fg: Color,
    pub border: Color,
    pub menu: Color,
    pub danger: Color,
}

impl Default for Chrome {
    fn default() -> Self {
        let c = Color::from_rgb8;
        Chrome {
            bar: c(0x1b, 0x1b, 0x1f),
            tab_active: c(0x0f, 0x0f, 0x12),
            hover: c(0x2a, 0x2a, 0x30),
            fg: c(0xe6, 0xe6, 0xea),
            muted: c(0x8c, 0x8c, 0x96),
            accent: c(0x5b, 0x9b, 0xff),
            accent_fg: c(0x0b, 0x0b, 0x0e),
            border: c(0x33, 0x33, 0x3a),
            menu: c(0x24, 0x24, 0x29),
            danger: c(0xe0, 0x5a, 0x5a),
        }
    }
}

#[derive(Debug, Clone)]
pub enum Message {
    /// Demande d'un autre lancement (serveur unique).
    #[cfg(unix)]
    Request(Box<Request>),
    Output(TermId, Vec<u8>),
    Exited(TermId),
    Input(TermId, Vec<u8>),
    Resize(TermId, GridSize),
    Scroll(TermId, i32),
    Palette(Box<Palette>),
    WindowFocus(window::Id, bool),
    WindowSize(window::Id, Size),
    CloseRequested(window::Id),
    WindowClosed(window::Id),
    Do(window::Id, Action),
    PaneClicked(window::Id, Pane),
    PaneResized(window::Id, pane_grid::ResizeEvent),
    CloseTabAt(window::Id, usize),
    /// Bouton pressé sur un onglet : choisi, et peut-être glissé.
    TabPress(window::Id, usize),
    /// En glissant un onglet, le pointeur passe sur l'onglet `usize`, à
    /// `f32` pixels de son bord gauche : au milieu, il le vise pour s'y
    /// joindre ; passé le milieu, il prend sa place.
    TabMove(window::Id, usize, f32),
    /// Le pointeur quitte la barre (en glissant : l'onglet sera détaché).
    BarExit(window::Id),
    /// Bouton gauche relâché n'importe où dans la fenêtre.
    Release(window::Id),
    Context(window::Id, TermId, Context),
    TabMenu(window::Id, usize),
    AppMenu(window::Id),
    CloseMenu(window::Id),
    /// Choix dans un menu : le menu se ferme, puis le message passe.
    Pick(window::Id, Box<Message>),
    Copy(String),
    Paste(TermId),
    Pasted(TermId, Option<String>),
    OpenUrl(String),
    /// Ctrl + clic sur un chemin (MLG-598) : ses formes possibles.
    OpenPath(TermId, Vec<String>),
    /// Montrer ce chemin dans HyprFiles.
    ShowPath(PathBuf),
    DetachTab(window::Id, usize),
    MoveTabTo(window::Id, usize, window::Id),
    /// L'onglet (premier numéro) rejoint l'autre en panneau.
    JoinTab(window::Id, usize, usize),
    /// Menu d'onglet : cet onglet d'un cran à gauche (-1) ou à droite (1).
    MoveTabAt(window::Id, usize, isize),
    /// Réponse à « Fermer quand même ? ».
    Confirm(window::Id, bool),
    /// Fenêtres et bureaux relevés quand un onglet quitte sa barre.
    Scene(Option<Box<hypr::Scene>>),
    /// Pendant qu'un onglet est tiré hors de sa barre : où est le curseur ?
    DragTick,
    Cursor(Option<(f32, f32)>),
    /// Poignée d'un panneau pressée : il part avec le pointeur.
    PaneGrip(window::Id, TermId),
    /// Onglet (ou panneau) relâché hors de sa barre, curseur à cette
    /// position du bureau.
    Dropped(window::Id, TabDrag, Option<(f32, f32)>),
    /// Adresse Hyprland de la fenêtre qui vient de prendre la main.
    Address(window::Id, Option<Box<hypr::Client>>),
    Drag(window::Id),
    ToggleMaximize(window::Id),
    Escape(window::Id),
    Enter(window::Id),
    /// Connexion Wayland d'une fenêtre ouverte, pour les fichiers qu'on y
    /// lâche (MLG-562).
    DndReady(window::Id, Option<hyprdesk_dnd::Handles>),
    /// Glisser-déposer Wayland : fichiers lâchés sur une fenêtre.
    Dnd(hyprdesk_dnd::Event),
    /// Option « Complétion à la saisie » (MLG-573).
    ToggleCompletion,
    /// Option « Intégration au shell » (MLG-574).
    ToggleIntegration,
    /// Option « Suggestion de l'historique » (MLG-575).
    ToggleGhost,
    /// Les historiques ont été lus.
    History(History),
    /// Accepter le texte fantôme du terminal : en entier, ou (`true`) son
    /// premier mot.
    GhostAccept(TermId, bool),
    /// Ctrl+clic sur un mot de l'écran : il s'insère à l'invite.
    Word(window::Id, TermId, String),
    /// Touche prise par la liste de complétion du terminal.
    CompleteKey(TermId, CompleteKey),
    /// Clic sur une proposition.
    CompletePick(TermId, usize),
    /// Propositions calculées pour une demande (son numéro, son préfixe).
    Candidates(TermId, u64, String, bool, Vec<Item>),
}

/// Ce que le clavier fait de la liste de complétion.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompleteKey {
    /// Ctrl+Espace : ouvrir la liste, même sans rien de tapé.
    Open,
    Next,
    Prev,
    Accept,
    Close,
}

/// Liste de complétion ouverte sous le curseur d'un terminal.
#[derive(Debug, Clone, PartialEq)]
pub struct Popup {
    pub term: TermId,
    /// Mot en cours quand la liste a été calculée.
    pub prefix: String,
    pub items: Vec<Item>,
    /// Proposition choisie ; aucune tant qu'on tape (les touches restent
    /// alors au shell).
    pub selected: Option<usize>,
    /// Place du curseur (colonne, ligne) quand la liste a été calculée.
    cursor: (usize, usize),
}

impl Popup {
    /// Le curseur et le mot en cours sont ceux de la liste.
    fn still_at(&self, screen: &Screen) -> bool {
        (screen.cursor.x, screen.cursor.y) == self.cursor
            && screen.scrolled_by == 0
            && hyprterm_vt::words::typing(screen).prefix == self.prefix
    }
}

/// Texte fantôme : la suite proposée pour la ligne en cours d'un terminal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ghost {
    pub term: TermId,
    /// Ligne de commande pour laquelle la suite vaut.
    line: String,
    pub suffix: String,
}

/// Lettres à taper avant que la liste s'ouvre d'elle-même.
const MIN_PREFIX: usize = 2;

/// Après une frappe, délai pendant lequel la sortie du shell est son écho
/// (la liste se recalcule) ; au-delà, c'est autre chose qui écrit.
const ECHO_DELAY: Duration = Duration::from_millis(1000);

/// Lignes d'écran et d'historique où chercher des mots déjà affichés.
const WORD_LINES: usize = 2000;

pub struct Tab {
    pub panes: pane_grid::State<TermId>,
    pub focus: Pane,
    /// Sortie arrivée pendant que l'onglet était caché.
    pub activity: bool,
    pub bell: bool,
}

impl Tab {
    fn new(term: TermId) -> Tab {
        let (panes, focus) = pane_grid::State::new(term);
        Tab {
            panes,
            focus,
            activity: false,
            bell: false,
        }
    }

    pub fn focused_term(&self) -> Option<TermId> {
        self.panes.get(self.focus).copied()
    }

    fn pane_of(&self, id: TermId) -> Option<Pane> {
        self.panes
            .iter()
            .find_map(|(p, t)| (*t == id).then_some(*p))
    }

    /// Panneaux dans l'ordre de lecture (haut en bas, gauche à droite).
    fn ordered(&self, size: Size) -> Vec<Pane> {
        let regions = self.panes.layout().pane_regions(PANE_SPACING, 50.0, size);
        let mut v: Vec<_> = regions.into_iter().collect();
        v.sort_by(|a, b| {
            (a.1.y, a.1.x)
                .partial_cmp(&(b.1.y, b.1.x))
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        v.into_iter().map(|(p, _)| p).collect()
    }
}

#[derive(Debug, Clone)]
pub enum Menu {
    Term {
        at: Point,
        link: Option<String>,
        /// Chemin existant sous le clic (MLG-598).
        path: Option<PathBuf>,
        selection: Option<String>,
    },
    /// Menu d'un onglet, ouvert sans le rendre courant.
    Tab {
        index: usize,
        at: Point,
    },
    App {
        at: Point,
    },
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Closing {
    Pane,
    Tab(usize),
    Window,
}

#[derive(Debug, Clone)]
pub struct Confirm {
    pub what: Closing,
    pub programs: Vec<String>,
}

#[derive(Debug, Clone, Copy)]
pub struct TabDrag {
    pub index: usize,
    /// Le pointeur a quitté la barre : relâché, l'onglet va dans la
    /// fenêtre HyprTerm sous le curseur, sinon dans une nouvelle fenêtre.
    pub out: bool,
    /// Un seul panneau de l'onglet, pris par sa poignée.
    pub pane: Option<TermId>,
    /// Onglet de la barre visé en son milieu : relâché, l'onglet tiré s'y
    /// joint en panneau (MLG-611).
    pub onto: Option<usize>,
}

pub struct Win {
    pub tabs: Vec<Tab>,
    pub active: usize,
    pub focused: bool,
    pub size: Size,
    pub menu: Option<Menu>,
    pub confirm: Option<Confirm>,
    pub drag: Option<TabDrag>,
    /// Un onglet d'une autre fenêtre survole celle-ci : où il irait.
    pub dropping: Option<Drop>,
    pub fullscreen: bool,
}

impl Win {
    fn new(tab: Tab) -> Win {
        Win {
            tabs: vec![tab],
            active: 0,
            focused: true,
            size: Size::new(900.0, 560.0),
            menu: None,
            confirm: None,
            drag: None,
            dropping: None,
            fullscreen: false,
        }
    }

    pub fn tab(&self) -> Option<&Tab> {
        self.tabs.get(self.active)
    }

    fn tab_mut(&mut self) -> Option<&mut Tab> {
        self.tabs.get_mut(self.active)
    }

    /// Taille de la zone des panneaux.
    pub fn body(&self) -> Size {
        Size::new(self.size.width, (self.size.height - BAR_HEIGHT).max(1.0))
    }

    fn select(&mut self, i: usize) {
        if i < self.tabs.len() {
            self.active = i;
            let t = &mut self.tabs[i];
            t.activity = false;
            t.bell = false;
        }
    }

    /// Retire un onglet ; l'onglet courant reste le même s'il est ailleurs.
    fn take_tab(&mut self, i: usize) -> Option<Tab> {
        if i >= self.tabs.len() {
            return None;
        }
        let t = self.tabs.remove(i);
        if i < self.active || self.active >= self.tabs.len() {
            self.active = self.active.saturating_sub(1);
        }
        Some(t)
    }

    /// L'onglet `i` greffé sur le panneau courant de l'onglet `into`, du
    /// côté `edge` ; l'onglet obtenu devient le courant, la main sur le
    /// panneau qui l'avait dans `i`.
    fn join(&mut self, i: usize, into: usize, edge: dock::Side) -> bool {
        if i == into || i >= self.tabs.len() || into >= self.tabs.len() {
            return false;
        }
        let (host, tab) = (&self.tabs[into], &self.tabs[i]);
        let moved = tab.focused_term();
        let Some(panes) = dock::graft(&host.panes, host.focus, edge, &tab.panes) else {
            return false;
        };
        self.tabs.remove(i);
        let into = if i < into { into - 1 } else { into };
        let host = &mut self.tabs[into];
        host.panes = panes;
        if let Some(p) = moved
            .and_then(|id| host.pane_of(id))
            .or_else(|| host.panes.iter().next().map(|(p, _)| *p))
        {
            host.focus = p;
        }
        self.select(into);
        true
    }

    /// L'onglet tiré passe sur l'onglet `i` (de `width` pixels), à `x` de son
    /// bord gauche : sa moitié centrale le vise pour une jonction ; au-delà,
    /// du côté opposé à celui d'où vient l'onglet tiré, celui-ci prend sa
    /// place ; du côté proche, rien (sinon le milieu serait inatteignable).
    fn drag_over(&mut self, i: usize, x: f32, width: f32) {
        let n = self.tabs.len();
        let Some(d) = &mut self.drag else {
            return;
        };
        d.out = false;
        d.onto = None;
        if d.index == i || i >= n || d.index >= n {
            return;
        }
        let at = (x / width.max(1.0)).clamp(0.0, 1.0);
        if (0.25..=0.75).contains(&at) {
            d.onto = Some(i);
            return;
        }
        let beyond = if i > d.index { at > 0.75 } else { at < 0.25 };
        if beyond {
            let t = self.tabs.remove(d.index);
            self.tabs.insert(i, t);
            d.index = i;
            self.active = i;
        }
    }

    /// Déplace l'onglet `i` d'un cran ; l'onglet courant reste le même.
    fn move_tab(&mut self, i: usize, d: isize) -> bool {
        let to = i as isize + d;
        if i >= self.tabs.len() || to < 0 || to as usize >= self.tabs.len() || d == 0 {
            return false;
        }
        let to = to as usize;
        let current = self.active;
        let t = self.tabs.remove(i);
        self.tabs.insert(to, t);
        self.active = if current == i {
            to
        } else if i < current && to >= current {
            current - 1
        } else if i > current && to <= current {
            current + 1
        } else {
            current
        };
        true
    }

    fn terms(&self) -> impl Iterator<Item = TermId> + '_ {
        self.tabs
            .iter()
            .flat_map(|t| t.panes.iter().map(|(_, id)| *id))
    }
}

pub struct App {
    #[cfg(unix)]
    server: Option<Arc<Server>>,
    pub terms: HashMap<TermId, Term>,
    pub windows: BTreeMap<window::Id, Win>,
    next_term: TermId,
    pub appearance: Appearance,
    pub chrome: Chrome,
    palette: Option<Palette>,
    /// Dernière fenêtre active (`--tab` y ouvre l'onglet).
    last: Option<window::Id>,
    /// Fenêtres et bureaux de Hyprland pendant qu'un onglet est tiré hors de
    /// sa barre.
    scene: Option<hypr::Scene>,
    /// Adresse Hyprland de chaque fenêtre, apprise quand elle prend la main.
    addresses: HashMap<window::Id, String>,
    pub options: Options,
    /// Liste de complétion ouverte (une seule à la fois).
    pub popup: Option<Popup>,
    /// Dernière frappe de texte : le terminal, l'instant, et si la liste
    /// a été demandée (Ctrl+Espace : elle suit alors la frappe dès la
    /// première lettre, une proposition choisie).
    typed: Option<(TermId, Instant, bool)>,
    /// Numéro de la dernière demande de propositions.
    complete_seq: u64,
    /// Commandes connues (historiques des shells, puis celui de HyprTerm).
    history: History,
    /// Les historiques du disque ont été lus (sinon `history` ne tient que
    /// les commandes de cette session).
    history_loaded: bool,
    /// Dernière commande lancée dans chaque terminal.
    last_command: HashMap<TermId, String>,
    /// Texte fantôme montré (un seul à la fois).
    pub ghost: Option<Ghost>,
}

pub fn window_settings() -> window::Settings {
    window::Settings {
        size: Size::new(900.0, 560.0),
        min_size: Some(Size::new(360.0, 200.0)),
        // Les onglets tiennent lieu de barre de titre.
        decorations: cfg!(windows),
        exit_on_close_request: false,
        #[cfg(unix)]
        platform_specific: window::settings::PlatformSpecific {
            application_id: APP_ID.into(),
            ..Default::default()
        },
        ..Default::default()
    }
}

impl App {
    pub fn boot(
        request: Request,
        #[cfg(unix)] server: Option<Arc<Server>>,
    ) -> (App, Task<Message>) {
        let mut app = App {
            #[cfg(unix)]
            server,
            terms: HashMap::new(),
            windows: BTreeMap::new(),
            next_term: 1,
            appearance: default_appearance(),
            chrome: Chrome::default(),
            palette: None,
            last: None,
            scene: None,
            addresses: HashMap::new(),
            options: Options::load(),
            popup: None,
            typed: None,
            complete_seq: 0,
            history: History::default(),
            history_loaded: false,
            last_command: HashMap::new(),
            ghost: None,
        };
        if cfg!(unix)
            && let Ok(p) = ThemeClient::new().palette()
        {
            app.apply_palette(&p);
        }
        let task = app.open(&request);
        let history = Task::perform(
            async {
                tokio::task::spawn_blocking(History::load)
                    .await
                    .unwrap_or_default()
            },
            Message::History,
        );
        (app, Task::batch([task, history]))
    }

    pub fn title(&self, id: window::Id) -> String {
        let Some(t) = self
            .windows
            .get(&id)
            .and_then(Win::tab)
            .and_then(Tab::focused_term)
            .and_then(|t| self.terms.get(&t))
        else {
            return "HyprTerm".into();
        };
        if t.exited {
            hyprdesk_i18n::tr!("{t} — terminé", t = t.label())
        } else {
            t.label()
        }
    }

    pub fn theme(&self, _id: window::Id) -> Theme {
        Theme::Dark
    }

    fn new_term(&mut self, req: &Request, cwd: Option<PathBuf>) -> TermId {
        let id = self.next_term;
        self.next_term += 1;
        let spec = term::spawn_spec(req, cwd, self.options.shell_integration);
        let mut t = Term::new(id, spec, req.args.hold);
        if let Some(p) = &self.palette {
            configure_colors(&mut t.screen, p);
        }
        self.terms.insert(id, t);
        id
    }

    /// Dossier du terminal qui a la main dans une fenêtre (un voisin s'y
    /// ouvre, comme dans gnome-terminal).
    fn focused_cwd(&self, win: window::Id) -> Option<PathBuf> {
        let t = self.windows.get(&win)?.tab()?.focused_term()?;
        self.terms.get(&t)?.cwd()
    }

    /// Une demande : nouvelle fenêtre, ou onglet de la dernière (`--tab`).
    fn open(&mut self, req: &Request) -> Task<Message> {
        if req.args.tab
            && let Some(w) = self.last.filter(|w| self.windows.contains_key(w))
        {
            let id = self.new_term(req, None);
            let win = self.windows.get_mut(&w).expect("fenêtre");
            win.tabs.push(Tab::new(id));
            let last = win.tabs.len() - 1;
            win.select(last);
            return window::gain_focus(w);
        }
        let id = self.new_term(req, None);
        self.open_window(Tab::new(id))
    }

    fn open_window(&mut self, tab: Tab) -> Task<Message> {
        let (id, task) = window::open(window_settings());
        self.windows.insert(id, Win::new(tab));
        self.last = Some(id);
        // Dès l'ouverture : les fichiers lâchés sur la fenêtre (MLG-562).
        task.then(|id| {
            window::run(id, |w| hyprdesk_dnd::handles(w))
                .map(move |handles| Message::DndReady(id, handles))
        })
    }

    fn apply_palette(&mut self, p: &Palette) {
        for t in self.terms.values_mut() {
            configure_colors(&mut t.screen, p);
        }
        let slot = |n: &str| p.slot(n).map(color);
        let d = Chrome::default();
        self.chrome = Chrome {
            bar: slot("surface").unwrap_or(d.bar),
            tab_active: slot("bg").unwrap_or(d.tab_active),
            hover: slot("surface_raised").unwrap_or(d.hover),
            fg: slot("fg").unwrap_or(d.fg),
            muted: slot("fg_muted").unwrap_or(d.muted),
            accent: slot("accent").unwrap_or(d.accent),
            accent_fg: slot("accent_fg").unwrap_or(d.accent_fg),
            border: slot("border").unwrap_or(d.border),
            menu: slot("surface_raised").unwrap_or(d.menu),
            danger: slot("danger").unwrap_or(d.danger),
        };
        let mono = p
            .fonts
            .as_ref()
            .and_then(|f| f.mono_family.clone())
            .or_else(|| {
                p.design
                    .as_ref()
                    .and_then(|d| d.typography.as_ref())
                    .and_then(|t| t.mono_family.clone())
            });
        if let Some(name) = mono
            && self.appearance.font == iced::Font::MONOSPACE
        {
            // Les noms de police d'iced sont `&'static str` : une fuite par thème.
            self.appearance.font = iced::Font::with_name(Box::leak(name.into_boxed_str()));
        }
        if let Some(size) = p.fonts.as_ref().and_then(|f| f.size) {
            self.appearance.size = size as f32;
        }
        self.palette = Some(p.clone());
    }

    /// Fenêtre, onglet et panneau d'un terminal.
    fn locate(&self, id: TermId) -> Option<(window::Id, usize, Pane)> {
        self.windows.iter().find_map(|(w, win)| {
            win.tabs
                .iter()
                .enumerate()
                .find_map(|(i, t)| t.pane_of(id).map(|p| (*w, i, p)))
        })
    }

    /// Retire un panneau ; l'onglet vide s'en va, la fenêtre vide se ferme.
    fn remove_pane(&mut self, w: window::Id, tab: usize, pane: Pane) -> Task<Message> {
        let Some(win) = self.windows.get_mut(&w) else {
            return Task::none();
        };
        let Some(t) = win.tabs.get_mut(tab) else {
            return Task::none();
        };
        let id = t.panes.get(pane).copied();
        if t.panes.len() > 1 {
            if let Some((_, sibling)) = t.panes.close(pane)
                && t.focus == pane
            {
                t.focus = sibling;
            }
        } else {
            win.take_tab(tab);
        }
        let empty = win.tabs.is_empty();
        if let Some(id) = id {
            self.terms.remove(&id);
        }
        if empty {
            return window::close(w);
        }
        Task::none()
    }

    fn remove_tab(&mut self, w: window::Id, i: usize) -> Task<Message> {
        let Some(win) = self.windows.get_mut(&w) else {
            return Task::none();
        };
        let Some(tab) = win.take_tab(i) else {
            return Task::none();
        };
        let empty = win.tabs.is_empty();
        for (_, id) in tab.panes.iter() {
            self.terms.remove(id);
        }
        if empty {
            return window::close(w);
        }
        Task::none()
    }

    /// Programmes qui tournent encore dans ce qu'on ferme.
    fn running(&self, ids: impl Iterator<Item = TermId>) -> Vec<String> {
        let mut v: Vec<String> = ids
            .filter_map(|id| self.terms.get(&id)?.running())
            .collect();
        v.sort();
        v.dedup();
        v
    }

    /// Fermer, après confirmation si un programme tourne encore.
    fn close(&mut self, w: window::Id, what: Closing, confirmed: bool) -> Task<Message> {
        let Some(win) = self.windows.get(&w) else {
            return Task::none();
        };
        if !confirmed {
            let ids: Vec<TermId> = match what {
                Closing::Pane => win.tab().and_then(Tab::focused_term).into_iter().collect(),
                Closing::Tab(i) => win
                    .tabs
                    .get(i)
                    .map(|t| t.panes.iter().map(|(_, id)| *id).collect())
                    .unwrap_or_default(),
                Closing::Window => win.terms().collect(),
            };
            let programs = self.running(ids.into_iter());
            if !programs.is_empty() {
                let win = self.windows.get_mut(&w).expect("fenêtre");
                win.menu = None;
                win.confirm = Some(Confirm { what, programs });
                return Task::none();
            }
        }
        match what {
            Closing::Pane => {
                let Some(t) = win.tab() else {
                    return Task::none();
                };
                let (tab, pane) = (win.active, t.focus);
                self.remove_pane(w, tab, pane)
            }
            Closing::Tab(i) => self.remove_tab(w, i),
            Closing::Window => {
                let ids: Vec<_> = win.terms().collect();
                for id in ids {
                    self.terms.remove(&id);
                }
                window::close(w)
            }
        }
    }

    fn split(&mut self, w: window::Id, axis: Option<Axis>) -> Task<Message> {
        let cwd = self.focused_cwd(w);
        let id = self.new_term(&Request::default(), cwd);
        let Some(win) = self.windows.get_mut(&w) else {
            self.terms.remove(&id);
            return Task::none();
        };
        let body = win.body();
        let Some(t) = win.tab_mut() else {
            self.terms.remove(&id);
            return Task::none();
        };
        t.panes.restore();
        let axis = axis.unwrap_or_else(|| {
            // Côte à côte si le panneau est nettement plus large que haut
            // (une cellule est deux fois plus haute que large).
            let r = t
                .panes
                .layout()
                .pane_regions(PANE_SPACING, 50.0, body)
                .get(&t.focus)
                .copied();
            match r {
                Some(r) if r.width < r.height * 1.6 => Axis::Horizontal,
                _ => Axis::Vertical,
            }
        });
        match t.panes.split(axis, t.focus, id) {
            Some((p, _)) => t.focus = p,
            None => {
                self.terms.remove(&id);
            }
        }
        Task::none()
    }

    /// L'onglet `i` rejoint l'onglet `into` de la même fenêtre : ses
    /// panneaux partagent le panneau courant de `into`, à droite s'il reste
    /// assez de colonnes de chaque côté, sinon en bas. Ses terminaux
    /// continuent.
    fn join_tab(&mut self, w: window::Id, i: usize, into: usize) -> Task<Message> {
        let Some(win) = self.windows.get_mut(&w) else {
            return Task::none();
        };
        let body = win.body();
        let Some(host) = win.tabs.get_mut(into) else {
            return Task::none();
        };
        host.panes.restore();
        let width = dock::regions(&host.panes, body, PANE_SPACING)
            .get(&host.focus)
            .map_or(body.width, |r| r.width);
        let cell = host
            .focused_term()
            .and_then(|id| self.terms.get(&id))
            .map_or(0, |t| t.screen.cell_width);
        win.join(i, into, join_side(width, cell));
        Task::none()
    }

    /// La fenêtre dont un onglet (ou un panneau) est tiré hors de la barre.
    fn dragged_out(&self) -> Option<(window::Id, TabDrag)> {
        self.windows
            .iter()
            .find_map(|(id, w)| w.drag.filter(|d| d.out).map(|d| (*id, d)))
    }

    fn clear_dropping(&mut self) {
        for w in self.windows.values_mut() {
            w.dropping = None;
        }
    }

    /// La fenêtre de Hyprland qui est l'une des nôtres.
    fn window_of(&self, c: &hypr::Client) -> Option<window::Id> {
        if let Some((w, _)) = self.addresses.iter().find(|(_, a)| **a == c.address) {
            return Some(*w);
        }
        // Jamais vue avec la main : la seule fenêtre inconnue de cette taille.
        let mut same = self.windows.iter().filter(|(id, win)| {
            !self.addresses.contains_key(id)
                && (win.size.width - c.size[0]).abs() < 2.0
                && (win.size.height - c.size[1]).abs() < 2.0
        });
        let (id, _) = same.next()?;
        same.next().is_none().then_some(*id)
    }

    /// Notre fenêtre sous le curseur (position du bureau), et la place du
    /// curseur dedans.
    fn under(&self, at: Option<(f32, f32)>) -> Option<(window::Id, Point)> {
        let (x, y) = at?;
        let c = self.scene.as_ref()?.top_at(x, y)?;
        if !c.ours(APP_ID) {
            return None;
        }
        Some((self.window_of(c)?, Point::new(x - c.at[0], y - c.at[1])))
    }

    fn over(&self, at: Option<(f32, f32)>) -> Option<window::Id> {
        self.under(at).map(|(w, _)| w)
    }

    /// Fenêtre HyprTerm sous le curseur et zone visée dedans. Un onglet ne
    /// vise que les autres fenêtres ; un panneau aussi la sienne, hors de
    /// lui-même.
    fn drop_target(
        &self,
        from: window::Id,
        drag: TabDrag,
        at: Option<(f32, f32)>,
    ) -> Option<(window::Id, Drop)> {
        let (to, local) = self.under(at)?;
        if to == from && drag.pane.is_none() {
            return None;
        }
        let win = self.windows.get(&to)?;
        let regions = win
            .tab()
            .map(|t| dock::regions(&t.panes, win.body(), PANE_SPACING))
            .unwrap_or_default();
        let drop = dock::zone(
            local,
            BAR_HEIGHT,
            crate::ui::tab_width(win),
            win.tabs.len(),
            &regions,
        )?;
        if to == from
            && let Some(own) = drag.pane.and_then(|id| win.tab()?.pane_of(id))
            && let Drop::Split(p, _) | Drop::Center(p) = drop
            && p == own
        {
            return None;
        }
        Some((to, drop))
    }

    /// Range l'onglet `i` de `from` dans `to` : panneau greffé près d'un
    /// bord, sinon onglet. Ses terminaux continuent ; `from` vide se ferme.
    fn dock(&mut self, from: window::Id, i: usize, to: window::Id, drop: Drop) -> Task<Message> {
        if from == to || !self.windows.contains_key(&to) {
            return Task::none();
        }
        let Some(win) = self.windows.get_mut(&from) else {
            return Task::none();
        };
        let Some(tab) = win.take_tab(i) else {
            return Task::none();
        };
        let empty = win.tabs.is_empty();
        self.place(to, tab, drop);
        let focus = window::gain_focus(to);
        if empty {
            Task::batch([window::close(from), focus])
        } else {
            focus
        }
    }

    /// Pose un onglet dans une fenêtre qui existe : greffé sur un panneau
    /// pour un bord, sinon onglet.
    fn place(&mut self, to: window::Id, tab: Tab, drop: Drop) {
        let target = self.windows.get_mut(&to).expect("fenêtre");
        target.dropping = None;
        let moved = tab.focused_term();
        let grafted = match drop {
            Drop::Split(pane, edge) => target.tab_mut().and_then(|t| {
                let panes = dock::graft(&t.panes, pane, edge, &tab.panes)?;
                t.panes = panes;
                t.focus = moved
                    .and_then(|id| t.pane_of(id))
                    .or_else(|| t.panes.iter().next().map(|(p, _)| *p))?;
                Some(())
            }),
            Drop::Tab(_) | Drop::Center(_) => None,
        };
        if grafted.is_none() {
            let at = match drop {
                Drop::Tab(k) => k.min(target.tabs.len()),
                _ => (target.active + 1).min(target.tabs.len()),
            };
            target.tabs.insert(at, tab);
            target.select(at);
        }
    }

    /// Déplace un panneau pris par sa poignée : vers une zone (de sa fenêtre
    /// ou d'une autre), sinon dans une nouvelle fenêtre. Son terminal
    /// continue.
    fn move_pane(
        &mut self,
        from: window::Id,
        id: TermId,
        to: Option<(window::Id, Drop)>,
    ) -> Task<Message> {
        let Some(win) = self.windows.get_mut(&from) else {
            return Task::none();
        };
        let Some(i) = win.tabs.iter().position(|t| t.pane_of(id).is_some()) else {
            return Task::none();
        };
        let t = &mut win.tabs[i];
        if t.panes.len() < 2 {
            // Seul dans son onglet : c'est l'onglet qui part.
            return match to {
                Some((to, drop)) if to != from => self.dock(from, i, to, drop),
                Some(_) => Task::none(),
                None => self.update(Message::DetachTab(from, i)),
            };
        }
        let Some(pane) = t.pane_of(id) else {
            return Task::none();
        };
        t.panes.restore();
        if let Some((_, sibling)) = t.panes.close(pane)
            && t.focus == pane
        {
            t.focus = sibling;
        }
        let tab = Tab::new(id);
        match to {
            Some((to, drop)) if self.windows.contains_key(&to) => {
                self.place(to, tab, drop);
                window::gain_focus(to)
            }
            _ => self.open_window(tab),
        }
    }

    fn act(&mut self, w: window::Id, a: Action) -> Task<Message> {
        use Action::*;
        let Some(win) = self.windows.get_mut(&w) else {
            return Task::none();
        };
        win.menu = None;
        self.popup = None;
        let n = win.tabs.len();
        let focused = win.tab().and_then(Tab::focused_term);
        match a {
            NewTab => {
                let cwd = self.focused_cwd(w);
                let id = self.new_term(&Request::default(), cwd);
                let win = self.windows.get_mut(&w).expect("fenêtre");
                // Juste après l'onglet courant, comme gnome-terminal.
                let at = (win.active + 1).min(win.tabs.len());
                win.tabs.insert(at, Tab::new(id));
                win.select(at);
            }
            NewWindow => {
                let cwd = self.focused_cwd(w);
                let id = self.new_term(&Request::default(), cwd);
                return self.open_window(Tab::new(id));
            }
            Split(axis) => return self.split(w, Some(axis)),
            SplitAuto => return self.split(w, None),
            ClosePane => return self.close(w, Closing::Pane, false),
            CloseTab => {
                let i = win.active;
                return self.close(w, Closing::Tab(i), false);
            }
            NextTab if n > 0 => win.select((win.active + 1) % n),
            PrevTab if n > 0 => win.select((win.active + n - 1) % n),
            GotoTab(i) => win.select(i),
            MoveTab(d) if n > 1 => {
                let to = (win.active as isize + d).rem_euclid(n as isize) as usize;
                let t = win.tabs.remove(win.active);
                win.tabs.insert(to, t);
                win.active = to;
            }
            NextPane | PrevPane | GotoPane(_) => {
                let body = win.body();
                if let Some(t) = win.tab_mut() {
                    let order = t.ordered(body);
                    let at = order.iter().position(|p| *p == t.focus).unwrap_or(0);
                    let len = order.len();
                    let next = match a {
                        NextPane if len > 0 => Some((at + 1) % len),
                        PrevPane if len > 0 => Some((at + len - 1) % len),
                        GotoPane(i) => (i < len).then_some(i),
                        _ => None,
                    };
                    if let Some(i) = next {
                        if t.panes.maximized().is_some() {
                            t.panes.maximize(order[i]);
                        }
                        t.focus = order[i];
                    }
                }
            }
            Zoom => {
                if let Some(t) = win.tab_mut() {
                    if t.panes.maximized().is_some() {
                        t.panes.restore();
                    } else if t.panes.len() > 1 {
                        t.panes.maximize(t.focus);
                    }
                }
            }
            Fullscreen => {
                win.fullscreen = !win.fullscreen;
                let mode = if win.fullscreen {
                    window::Mode::Fullscreen
                } else {
                    window::Mode::Windowed
                };
                return window::set_mode(w, mode);
            }
            Maximize => return window::toggle_maximize(w),
            ScrollLines(k) | ScrollPages(k) => {
                if let Some(t) = focused.and_then(|id| self.terms.get_mut(&id)) {
                    let k = if matches!(a, ScrollPages(_)) {
                        k * t.screen.lines().saturating_sub(1).max(1) as i32
                    } else {
                        k
                    };
                    t.scroll(k);
                }
            }
            ScrollTop | ScrollBottom => {
                if let Some(t) = focused.and_then(|id| self.terms.get_mut(&id)) {
                    t.screen.scrolled_by = if a == ScrollTop {
                        t.screen.history.count()
                    } else {
                        0
                    };
                }
            }
            FontBigger => self.appearance.size = (self.appearance.size + 1.0).min(72.0),
            FontSmaller => self.appearance.size = (self.appearance.size - 1.0).max(6.0),
            FontReset => self.appearance.size = DEFAULT_SIZE,
            ContextMenu => {
                let at = Point::new(
                    (win.size.width - crate::ui::MENU_WIDTH) / 2.0,
                    win.size.height / 4.0,
                );
                win.menu = Some(Menu::Term {
                    at,
                    link: None,
                    path: None,
                    selection: None,
                });
            }
            NextTab | PrevTab | MoveTab(_) => {}
        }
        Task::none()
    }

    pub fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            #[cfg(unix)]
            Message::Request(r) => return self.open(&r),
            Message::Output(id, bytes) => {
                let Some(t) = self.terms.get_mut(&id) else {
                    return Task::none();
                };
                let effects = t.output(&bytes);
                let mut tasks = Vec::new();
                let place = self.locate(id);
                for e in effects {
                    match e {
                        Effect::Copy(text, false) => tasks.push(iced::clipboard::write(text)),
                        Effect::Copy(text, true) => {
                            tasks.push(iced::clipboard::write_primary(text))
                        }
                        Effect::Bell => {
                            if let Some((w, i, _)) = place
                                && let Some(win) = self.windows.get_mut(&w)
                                && (i != win.active || !win.focused)
                            {
                                win.tabs[i].bell = true;
                            }
                        }
                        Effect::Command(cmd) => tasks.push(self.note_command(id, &cmd, None)),
                        Effect::Finished(status) => {
                            // Introuvable : à ne plus proposer.
                            if status == Some(history::NOT_FOUND)
                                && let Some(cmd) = self.last_command.get(&id).cloned()
                            {
                                tasks.push(self.note_command(id, &cmd, status));
                            }
                        }
                        Effect::Title => {}
                    }
                }
                if let Some((w, i, _)) = place
                    && let Some(win) = self.windows.get_mut(&w)
                    && i != win.active
                {
                    win.tabs[i].activity = true;
                }
                self.refresh_ghost(id);
                // L'écho d'une frappe : le mot en cours a changé. Une autre
                // sortie périme la liste si elle a touché à la ligne en cours.
                match self.typed {
                    Some((t, at, forced)) if t == id && at.elapsed() < ECHO_DELAY => {
                        tasks.push(self.refresh_completion(id, forced));
                    }
                    _ => {
                        if let Some(p) = self.popup.as_ref().filter(|p| p.term == id)
                            && self.terms.get(&id).is_none_or(|t| !p.still_at(&t.screen))
                        {
                            self.popup = None;
                        }
                    }
                }
                return Task::batch(tasks);
            }
            Message::Exited(id) => {
                let Some(t) = self.terms.get_mut(&id) else {
                    return Task::none();
                };
                if t.hold {
                    t.exited = true;
                    return Task::none();
                }
                self.last_command.remove(&id);
                self.close_ghost(id);
                if let Some((w, tab, pane)) = self.locate(id) {
                    return self.remove_pane(w, tab, pane);
                }
                self.terms.remove(&id);
            }
            Message::Input(id, bytes) => {
                if self.terms.get(&id).is_some_and(|t| t.exited) {
                    // Programme fini (--hold) : une touche ferme le panneau.
                    if let Some((w, tab, pane)) = self.locate(id) {
                        return self.remove_pane(w, tab, pane);
                    }
                }
                if let Some(t) = self.terms.get_mut(&id) {
                    t.input(&bytes);
                }
                if self.options.completion && complete::is_typing(&bytes) {
                    let forced = matches!(self.typed, Some((t, _, true)) if t == id);
                    self.typed = Some((id, Instant::now(), forced));
                } else {
                    self.typed = None;
                    self.close_popup(id);
                }
            }
            Message::Resize(id, g) => {
                self.close_popup(id);
                self.close_ghost(id);
                if let Some(t) = self.terms.get_mut(&id) {
                    t.resize(g);
                }
            }
            Message::Scroll(id, n) => {
                self.close_popup(id);
                if let Some(t) = self.terms.get_mut(&id) {
                    t.scroll(n);
                }
            }
            Message::Palette(p) => self.apply_palette(&p),
            Message::WindowFocus(w, f) => {
                if !f {
                    self.popup = None;
                }
                if let Some(win) = self.windows.get_mut(&w) {
                    win.focused = f;
                    if f {
                        self.last = Some(w);
                        let i = win.active;
                        if let Some(t) = win.tabs.get_mut(i) {
                            t.bell = false;
                        }
                        // Hyprland vient de lui donner la main : c'est sa
                        // fenêtre active, dont on retient l'adresse.
                        return Task::perform(hypr::active(), move |c| {
                            Message::Address(w, c.map(Box::new))
                        });
                    }
                }
            }
            Message::Address(w, Some(c)) => {
                trace(format_args!(
                    "focus {w:?} = {} (pid {}, {})",
                    c.address, c.pid, c.class
                ));
                if c.ours(APP_ID) && self.windows.get(&w).is_some_and(|win| win.focused) {
                    self.addresses.retain(|_, a| *a != c.address);
                    self.addresses.insert(w, c.address);
                }
            }
            Message::Address(_, None) => {}
            Message::WindowSize(w, s) => {
                if let Some(win) = self.windows.get_mut(&w) {
                    win.size = s;
                }
            }
            Message::CloseRequested(w) => return self.close(w, Closing::Window, false),
            Message::WindowClosed(w) => {
                hyprdesk_dnd::unregister(w);
                self.addresses.remove(&w);
                if let Some(win) = self.windows.remove(&w) {
                    for id in win.terms() {
                        self.terms.remove(&id);
                    }
                }
                if self.windows.is_empty() {
                    return iced::exit();
                }
            }
            Message::Do(w, a) => return self.act(w, a),
            Message::PaneClicked(w, p) => {
                self.popup = None;
                if let Some(win) = self.windows.get_mut(&w) {
                    win.menu = None;
                    if let Some(t) = win.tab_mut() {
                        t.focus = p;
                    }
                }
            }
            Message::PaneResized(w, e) => {
                if let Some(t) = self.windows.get_mut(&w).and_then(Win::tab_mut) {
                    t.panes.resize(e.split, e.ratio);
                }
            }
            Message::CloseTabAt(w, i) => return self.close(w, Closing::Tab(i), false),
            Message::TabPress(w, i) => {
                self.popup = None;
                if let Some(win) = self.windows.get_mut(&w) {
                    win.menu = None;
                    win.select(i);
                    win.drag = Some(TabDrag {
                        index: i,
                        out: false,
                        pane: None,
                        onto: None,
                    });
                }
            }
            Message::TabMove(w, i, x) => {
                if let Some(win) = self.windows.get_mut(&w)
                    && win.drag.is_some_and(|d| d.pane.is_none())
                {
                    let width = crate::ui::tab_width(win);
                    win.drag_over(i, x, width);
                    // Revenu dans sa barre : plus rien ailleurs.
                    self.clear_dropping();
                }
            }
            Message::BarExit(w) => {
                if let Some(d) = self.windows.get_mut(&w).and_then(|w| w.drag.as_mut())
                    && d.pane.is_none()
                {
                    d.out = true;
                    d.onto = None;
                    return Task::perform(hypr::scene(), |s| Message::Scene(s.map(Box::new)));
                }
            }
            Message::Scene(s) => {
                trace(format_args!(
                    "scene: {} clients, visible {:?}",
                    s.as_ref().map_or(0, |s| s.clients.len()),
                    s.as_ref().map(|s| &s.visible)
                ));
                if self.dragged_out().is_some() {
                    self.scene = s.map(|s| *s);
                }
            }
            Message::DragTick => {
                if self.dragged_out().is_some() {
                    return Task::perform(hypr::cursor(), Message::Cursor);
                }
            }
            Message::Cursor(at) => {
                let target = self
                    .dragged_out()
                    .and_then(|(from, d)| self.drop_target(from, d, at));
                trace(format_args!("cursor {at:?} -> {target:?}"));
                self.clear_dropping();
                if let Some((w, drop)) = target
                    && let Some(win) = self.windows.get_mut(&w)
                {
                    win.dropping = Some(drop);
                }
            }
            Message::Release(w) => {
                // Hyprland garde le pointeur à la fenêtre de l'appui : le
                // relâchement arrive ici même au-dessus d'une autre fenêtre.
                let drag = self.windows.get_mut(&w).and_then(|w| w.drag.take());
                trace(format_args!(
                    "release in {w:?}, drag {drag:?}, scene {}",
                    self.scene.is_some()
                ));
                // Relâché au milieu d'un autre onglet : il s'y joint.
                if let Some(d) = drag
                    && !d.out
                    && let Some(k) = d.onto
                {
                    return self.join_tab(w, d.index, k);
                }
                if let Some(d) = drag
                    && d.out
                {
                    self.clear_dropping();
                    if self.scene.is_none() {
                        // Sans Hyprland, pas d'autre fenêtre à viser : un
                        // onglet se détache, un panneau reste où il est.
                        return match d.pane {
                            None => self.update(Message::DetachTab(w, d.index)),
                            Some(_) => Task::none(),
                        };
                    }
                    // Position au moment du relâchement, pas celle d'il y a
                    // un battement.
                    return Task::perform(hypr::cursor(), move |at| Message::Dropped(w, d, at));
                }
            }
            Message::PaneGrip(w, id) => {
                if let Some(win) = self.windows.get_mut(&w) {
                    win.menu = None;
                    let index = win.active;
                    if let Some(t) = win.tab_mut()
                        && let Some(p) = t.pane_of(id)
                    {
                        t.focus = p;
                        win.drag = Some(TabDrag {
                            index,
                            out: true,
                            pane: Some(id),
                            onto: None,
                        });
                        return Task::perform(hypr::scene(), |s| Message::Scene(s.map(Box::new)));
                    }
                }
            }
            Message::Dropped(w, d, at) => {
                let target = self.drop_target(w, d, at);
                let over = self.over(at);
                trace(format_args!(
                    "dropped from {w:?} at {at:?} -> {target:?}; addresses {:?}; ours {:?}",
                    self.addresses,
                    self.scene.as_ref().map(|s| s
                        .clients
                        .iter()
                        .filter(|c| c.ours(APP_ID))
                        .map(|c| (&c.address, c.at, c.size, c.workspace.id))
                        .collect::<Vec<_>>())
                ));
                self.scene = None;
                return match (d.pane, target) {
                    (None, Some((to, drop))) => self.dock(w, d.index, to, drop),
                    (None, None) => self.update(Message::DetachTab(w, d.index)),
                    (Some(id), Some(to)) => self.move_pane(w, id, Some(to)),
                    // Panneau relâché sur une fenêtre HyprTerm hors de toute
                    // zone (sur lui-même, entre deux panneaux) : il reste.
                    (Some(_), None) if over.is_some() => Task::none(),
                    (Some(id), None) => self.move_pane(w, id, None),
                };
            }
            Message::Context(w, id, c) => {
                self.popup = None;
                let cwd = self.terms.get(&id).and_then(Term::prompt_cwd);
                let path = resolve_path(&c.paths, cwd.as_deref());
                if let Some(win) = self.windows.get_mut(&w) {
                    if let Some(t) = win.tab_mut()
                        && let Some(p) = t.pane_of(id)
                    {
                        t.focus = p;
                    }
                    win.menu = Some(Menu::Term {
                        at: c.position,
                        link: c.link,
                        path,
                        selection: c.selection,
                    });
                }
            }
            Message::TabMenu(w, i) => {
                if let Some(win) = self.windows.get_mut(&w) {
                    // Le menu porte sur cet onglet, sans en faire le courant :
                    // seul le clic gauche choisit l'onglet.
                    self.popup = None;
                    let x = crate::ui::tab_x(win, i);
                    win.menu = Some(Menu::Tab {
                        index: i,
                        at: Point::new(x, BAR_HEIGHT),
                    });
                }
            }
            Message::AppMenu(w) => {
                if let Some(win) = self.windows.get_mut(&w) {
                    let x = (win.size.width - crate::ui::MENU_WIDTH - 4.0).max(0.0);
                    win.menu = match win.menu {
                        Some(Menu::App { .. }) => None,
                        _ => Some(Menu::App {
                            at: Point::new(x, BAR_HEIGHT),
                        }),
                    };
                }
            }
            Message::CloseMenu(w) => {
                if let Some(win) = self.windows.get_mut(&w) {
                    win.menu = None;
                }
            }
            Message::Pick(w, m) => {
                if let Some(win) = self.windows.get_mut(&w) {
                    win.menu = None;
                }
                return self.update(*m);
            }
            Message::Copy(t) => return iced::clipboard::write(t),
            Message::Paste(id) => {
                return iced::clipboard::read().map(move |t| Message::Pasted(id, t));
            }
            Message::Pasted(id, Some(text)) => {
                if let Some(t) = self.terms.get_mut(&id) {
                    let b = hyprterm_view::paste_bytes(&text, t.screen.modes.bracketed_paste);
                    t.input(&b);
                }
            }
            Message::Pasted(_, None) => {}
            Message::DndReady(w, handles) => {
                if let Some(handles) = handles {
                    hyprdesk_dnd::register(w, handles);
                }
            }
            // Fichiers lâchés : leurs chemins, cités pour le shell, collés
            // dans le terminal sous le pointeur, comme gnome-terminal.
            Message::Dnd(hyprdesk_dnd::Event::Received { window, at, paths }) => {
                if let Some(id) = self.term_at(window, at) {
                    return self.update(Message::Pasted(id, Some(quoted_paths(&paths))));
                }
            }
            Message::Dnd(_) => {}
            Message::OpenUrl(url) => open_url(&url),
            Message::OpenPath(id, paths) => {
                let cwd = self.terms.get(&id).and_then(Term::prompt_cwd);
                if let Some(path) = resolve_path(&paths, cwd.as_deref()) {
                    show_in_files(&path);
                }
            }
            Message::ShowPath(path) => show_in_files(&path),
            Message::DetachTab(w, i) => {
                let Some(win) = self.windows.get_mut(&w) else {
                    return Task::none();
                };
                // Seul onglet : la fenêtre reste telle quelle.
                if win.tabs.len() < 2 {
                    return Task::none();
                }
                let Some(tab) = win.take_tab(i) else {
                    return Task::none();
                };
                return self.open_window(tab);
            }
            Message::JoinTab(w, i, into) => return self.join_tab(w, i, into),
            Message::MoveTabAt(w, i, d) => {
                if let Some(win) = self.windows.get_mut(&w) {
                    win.move_tab(i, d);
                }
            }
            Message::MoveTabTo(w, i, to) => {
                if w == to || !self.windows.contains_key(&to) {
                    return Task::none();
                }
                let Some(win) = self.windows.get_mut(&w) else {
                    return Task::none();
                };
                let Some(tab) = win.take_tab(i) else {
                    return Task::none();
                };
                let empty = win.tabs.is_empty();
                let target = self.windows.get_mut(&to).expect("fenêtre");
                target.tabs.push(tab);
                let last = target.tabs.len() - 1;
                target.select(last);
                let focus = window::gain_focus(to);
                return if empty {
                    Task::batch([window::close(w), focus])
                } else {
                    focus
                };
            }
            Message::Confirm(w, yes) => {
                let c = self.windows.get_mut(&w).and_then(|win| win.confirm.take());
                if let Some(c) = c
                    && yes
                {
                    return self.close(w, c.what, true);
                }
            }
            Message::Drag(w) => return window::drag(w),
            Message::ToggleMaximize(w) => return window::toggle_maximize(w),
            Message::Escape(w) => {
                if let Some(win) = self.windows.get_mut(&w) {
                    win.menu = None;
                    win.confirm = None;
                }
            }
            Message::Enter(w) => {
                if self.windows.get(&w).is_some_and(|w| w.confirm.is_some()) {
                    return self.update(Message::Confirm(w, true));
                }
            }
            Message::ToggleCompletion => {
                self.options.completion = !self.options.completion;
                self.options.save();
                self.popup = None;
                self.typed = None;
            }
            Message::ToggleIntegration => {
                self.options.shell_integration = !self.options.shell_integration;
                self.options.save();
            }
            Message::ToggleGhost => {
                self.options.ghost = !self.options.ghost;
                self.options.save();
                self.ghost = None;
            }
            Message::History(read) => {
                // Ce qui a été noté pendant la lecture vient après.
                let noted = std::mem::take(&mut self.history);
                self.history = read.followed_by(noted);
                self.history_loaded = true;
            }
            Message::GhostAccept(id, word) => {
                let Some(g) = self.ghost.take().filter(|g| g.term == id) else {
                    return Task::none();
                };
                if let Some(t) = self.terms.get_mut(&id)
                    && hyprterm_vt::words::command_line(&t.screen).as_deref() == Some(&g.line)
                {
                    let text = if word {
                        crate::suggest::first_word(&g.suffix)
                    } else {
                        &g.suffix
                    };
                    t.input(text.as_bytes());
                    self.close_popup(id);
                    self.typed = None;
                }
            }
            Message::Word(w, id, word) => {
                // Le panneau cliqué prend le clavier : le mot va chez lui.
                if let Some(t) = self.windows.get_mut(&w).and_then(Win::tab_mut)
                    && let Some(p) = t.pane_of(id)
                {
                    t.focus = p;
                }
                self.popup = None;
                self.typed = None;
                if let Some(t) = self.terms.get_mut(&id).filter(|t| !t.exited) {
                    t.screen.scrolled_by = 0;
                    let prefix = hyprterm_vt::words::typing(&t.screen).prefix;
                    // Le mot cliqué finit celui qu'on tapait, sinon il
                    // s'ajoute tel quel.
                    let rest = match word.strip_prefix(prefix.as_str()) {
                        Some(rest) if !rest.is_empty() => rest,
                        _ => word.as_str(),
                    };
                    let b = hyprterm_view::paste_bytes(rest, t.screen.modes.bracketed_paste);
                    t.input(&b);
                }
            }
            Message::CompleteKey(id, CompleteKey::Open) => {
                // L'écho d'une frappe encore en route recalculera la liste,
                // toujours demandée.
                self.typed = Some((id, Instant::now(), true));
                if let Some(t) = self.terms.get_mut(&id) {
                    t.screen.scrolled_by = 0;
                }
                return self.refresh_completion(id, true);
            }
            Message::CompleteKey(id, key) => {
                let Some(p) = self.popup.as_mut().filter(|p| p.term == id) else {
                    return Task::none();
                };
                let n = p.items.len();
                match key {
                    CompleteKey::Next => {
                        p.selected = Some(p.selected.map_or(0, |i| (i + 1) % n.max(1)));
                    }
                    // Remonter au-dessus de la première rend la main au shell.
                    CompleteKey::Prev => {
                        p.selected = p.selected.and_then(|i| i.checked_sub(1));
                        if p.selected.is_none()
                            && let Some(t) = &mut self.typed
                        {
                            t.2 = false;
                        }
                    }
                    CompleteKey::Accept => {
                        if let Some(i) = p.selected {
                            return self.update(Message::CompletePick(id, i));
                        }
                    }
                    CompleteKey::Close | CompleteKey::Open => {
                        self.popup = None;
                        self.typed = None;
                    }
                }
            }
            Message::CompletePick(id, i) => {
                let Some(p) = self.popup.take().filter(|p| p.term == id) else {
                    return Task::none();
                };
                self.typed = None;
                if let Some(item) = p.items.get(i)
                    && let Some(t) = self.terms.get_mut(&id)
                    // Le mot n'a pas changé depuis le calcul de la liste.
                    && p.still_at(&t.screen)
                {
                    t.input(&complete::insertion(&p.prefix, item));
                }
            }
            Message::Candidates(id, seq, prefix, forced, items) => {
                // Une demande plus récente est partie, ou le mot a changé.
                let Some(cursor) = self
                    .terms
                    .get(&id)
                    .filter(|_| seq == self.complete_seq)
                    .filter(|t| hyprterm_vt::words::typing(&t.screen).prefix == prefix)
                    .map(|t| (t.screen.cursor.x, t.screen.cursor.y))
                else {
                    return Task::none();
                };
                if items.is_empty() {
                    self.close_popup(id);
                    return Task::none();
                }
                // La proposition choisie le reste si elle est encore là.
                let kept = self
                    .popup
                    .as_ref()
                    .filter(|p| p.term == id)
                    .and_then(|p| p.items.get(p.selected?))
                    .and_then(|old| items.iter().position(|i| i == old));
                self.popup = Some(Popup {
                    term: id,
                    prefix,
                    selected: kept.or(forced.then_some(0)),
                    items,
                    cursor,
                });
            }
        }
        Task::none()
    }

    fn close_ghost(&mut self, id: TermId) {
        if self.ghost.as_ref().is_some_and(|g| g.term == id) {
            self.ghost = None;
        }
    }

    /// Recalcule le texte fantôme du terminal d'après ce que son écran
    /// montre : une ligne de commande marquée par le shell (OSC 133 ; B),
    /// le curseur à sa fin, aucun programme en cours.
    fn refresh_ghost(&mut self, id: TermId) {
        let found = self
            .terms
            .get(&id)
            .filter(|_| self.options.ghost)
            // Sans marque (commande en cours, shell sans intégration) : rien
            // à lire, et pas de question à poser au système.
            .filter(|t| t.screen.input_start().is_some())
            .and_then(|t| Some((t, hyprterm_vt::words::command_line(&t.screen)?)))
            .filter(|(t, line)| !line.is_empty() && t.at_prompt())
            .and_then(|(t, line)| {
                // Même ligne qu'avant : la suite tient toujours.
                if let Some(g) = self
                    .ghost
                    .as_ref()
                    .filter(|g| g.term == id && g.line == line)
                {
                    return Some(g.clone());
                }
                let suffix = crate::suggest::suggest(
                    &line,
                    t.prompt_cwd().as_deref(),
                    self.last_command.get(&id).map(String::as_str),
                    &self.history,
                )?;
                Some(Ghost {
                    term: id,
                    line,
                    suffix,
                })
            });
        match found {
            Some(g) => self.ghost = Some(g),
            None => self.close_ghost(id),
        }
    }

    /// Le shell annonce une commande (OSC 133 ; C), ou qu'il ne l'a pas
    /// trouvée (`status`) : elle entre dans l'historique, en mémoire et sur
    /// disque.
    fn note_command(&mut self, id: TermId, cmd: &str, status: Option<i32>) -> Task<Message> {
        self.close_ghost(id);
        let Some(cmd) = history::keep(cmd).filter(|_| self.options.ghost) else {
            return Task::none();
        };
        let cwd = self.terms.get(&id).and_then(Term::prompt_cwd);
        let entry = history::Entry::now(cmd.to_owned(), cwd, status);
        self.history.push(entry.clone());
        if status.is_none() {
            self.last_command.insert(id, cmd.to_owned());
        }
        Task::future(async move {
            let _ = tokio::task::spawn_blocking(move || history::record(&entry)).await;
        })
        .discard()
    }

    fn close_popup(&mut self, id: TermId) {
        if self.popup.as_ref().is_some_and(|p| p.term == id) {
            self.popup = None;
        }
    }

    /// Recalcule la liste pour le mot en cours du terminal : les mots de
    /// l'écran sont relevés ici, le disque est lu dans une tâche à part.
    /// `forced` : liste demandée (Ctrl+Espace), même sans rien de tapé.
    fn refresh_completion(&mut self, id: TermId, forced: bool) -> Task<Message> {
        let query = self
            .terms
            .get(&id)
            .filter(|_| self.options.completion)
            // Une suite est déjà proposée en gris : la liste ne s'ouvre
            // que demandée.
            .filter(|_| forced || self.ghost.as_ref().is_none_or(|g| g.term != id))
            .filter(|t| t.at_prompt())
            .and_then(|t| {
                let typing = hyprterm_vt::words::typing(&t.screen);
                (forced || typing.prefix.chars().count() >= MIN_PREFIX).then(|| {
                    Query {
                        words: hyprterm_vt::words::matching(
                            &t.screen,
                            &typing.prefix,
                            WORD_LINES,
                            complete::MAX_ITEMS,
                        ),
                        prefix: typing.prefix,
                        command: typing.command,
                        cwd: t.cwd(),
                        ..Query::default()
                    }
                    .with_env()
                })
            });
        // Chaque passage périme la demande précédente.
        self.complete_seq += 1;
        let Some(query) = query else {
            self.close_popup(id);
            return Task::none();
        };
        let seq = self.complete_seq;
        let prefix = query.prefix.clone();
        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || complete::candidates(&query))
                    .await
                    .unwrap_or_default()
            },
            move |items| Message::Candidates(id, seq, prefix.clone(), forced, items),
        )
    }

    /// Touche que la liste de complétion du terminal prend avant le
    /// programme (MLG-573). Tant qu'aucune proposition n'est choisie, seules
    /// Bas (entrer dans la liste) et Ctrl+Espace sont prises : Entrée, Tab,
    /// Haut et Échap restent au shell.
    pub fn complete_key(
        &self,
        id: TermId,
        key: &iced::keyboard::Key,
        m: iced::keyboard::Modifiers,
    ) -> Option<Message> {
        use iced::keyboard::{Key, Modifiers, key::Named};
        let msg = |k| Some(Message::CompleteKey(id, k));
        let Key::Named(named) = key else {
            return None;
        };
        // Texte fantôme (MLG-575) : Droite ou Fin l'acceptent en entier,
        // Ctrl+Droite mot à mot.
        if self.ghost.as_ref().is_some_and(|g| g.term == id) {
            match named {
                Named::ArrowRight | Named::End if m.is_empty() => {
                    return Some(Message::GhostAccept(id, false));
                }
                Named::ArrowRight if m == Modifiers::CTRL => {
                    return Some(Message::GhostAccept(id, true));
                }
                _ => {}
            }
        }
        if !self.options.completion {
            return None;
        }
        if *named == Named::Space && m == Modifiers::CTRL {
            return self
                .terms
                .get(&id)
                .is_some_and(|t| t.at_prompt())
                .then_some(Message::CompleteKey(id, CompleteKey::Open));
        }
        let popup = self.popup.as_ref().filter(|p| p.term == id)?;
        let chosen = popup.selected.is_some();
        match named {
            Named::ArrowDown if m.is_empty() => msg(CompleteKey::Next),
            Named::ArrowUp if m.is_empty() && chosen => msg(CompleteKey::Prev),
            Named::Tab if m == Modifiers::SHIFT && chosen => msg(CompleteKey::Prev),
            Named::Enter | Named::Tab if m.is_empty() && chosen => msg(CompleteKey::Accept),
            Named::Escape if m.is_empty() && chosen => msg(CompleteKey::Close),
            _ => None,
        }
    }

    pub fn view(&self, id: window::Id) -> Element<'_, Message> {
        crate::ui::window(self, id)
    }

    pub fn subscription(&self) -> Subscription<Message> {
        let mut subs = vec![
            window::close_events().map(Message::WindowClosed),
            window::close_requests().map(Message::CloseRequested),
            event::listen_with(events),
        ];
        if cfg!(unix) {
            subs.push(Subscription::run(palette));
        }
        subs.push(Subscription::run(hyprdesk_dnd::events).map(Message::Dnd));
        // Un onglet tiré hors de sa barre : le curseur est suivi par Hyprland.
        if self.scene.is_some() && self.dragged_out().is_some() {
            subs.push(iced::time::every(Duration::from_millis(33)).map(|_| Message::DragTick));
        }
        #[cfg(unix)]
        if let Some(s) = &self.server {
            subs.push(
                Subscription::run_with(s.clone(), ipc::subscription)
                    .map(|r| Message::Request(Box::new(r))),
            );
        }
        // La lecture d'un programme ne démarre qu'une fois celui-ci lancé
        // (première taille connue).
        subs.extend(
            self.terms
                .values()
                .filter(|t| t.started())
                .map(|t| Subscription::run_with(t.id, term::output)),
        );
        Subscription::batch(subs)
    }
}

impl App {
    /// Terminal sous le point `at` de la fenêtre `w` ; à défaut, celui qui a
    /// le focus (MLG-562).
    fn term_at(&self, w: window::Id, at: Point) -> Option<TermId> {
        let win = self.windows.get(&w)?;
        let tab = win.tab()?;
        let inside = Point::new(at.x, at.y - BAR_HEIGHT);
        tab.panes
            .layout()
            .pane_regions(PANE_SPACING, 50.0, win.body())
            .into_iter()
            .find(|(_, region)| region.contains(inside))
            .and_then(|(pane, _)| tab.panes.get(pane).copied())
            .or_else(|| tab.focused_term())
    }
}

/// Chemins collés dans le terminal : cités pour le shell, séparés et suivis
/// d'une espace.
pub fn quoted_paths(paths: &[PathBuf]) -> String {
    paths
        .iter()
        .map(|p| shell_quote(&p.to_string_lossy()) + " ")
        .collect()
}

fn shell_quote(text: &str) -> String {
    let plain = |c: char| c.is_ascii_alphanumeric() || "/._-+:,@%=".contains(c);
    if !text.is_empty() && text.chars().all(plain) {
        text.to_string()
    } else {
        format!("'{}'", text.replace('\'', "'\\''"))
    }
}

/// Trace du glisser entre fenêtres, sur la sortie d'erreur, quand
/// `HYPRTERM_TRACE_DND` est posée (MLG-496).
fn trace(args: std::fmt::Arguments) {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    if *ON.get_or_init(|| std::env::var_os("HYPRTERM_TRACE_DND").is_some()) {
        eprintln!("hyprterm dnd: {args}");
    }
}

fn events(e: iced::Event, status: event::Status, id: window::Id) -> Option<Message> {
    use iced::keyboard::{self, key::Named};
    use iced::{Event, mouse};
    match e {
        Event::Window(window::Event::Focused) => Some(Message::WindowFocus(id, true)),
        Event::Window(window::Event::Unfocused) => Some(Message::WindowFocus(id, false)),
        Event::Window(window::Event::Opened { size, .. } | window::Event::Resized(size)) => {
            Some(Message::WindowSize(id, size))
        }
        Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
            Some(Message::Release(id))
        }
        Event::Keyboard(keyboard::Event::KeyPressed {
            key: keyboard::Key::Named(n),
            ..
        }) if status == event::Status::Ignored => match n {
            Named::Escape => Some(Message::Escape(id)),
            Named::Enter => Some(Message::Enter(id)),
            _ => None,
        },
        _ => None,
    }
}

/// Couleurs du thème du bureau dans un écran : 16 couleurs ANSI, texte,
/// fond, curseur, sélection.
fn configure_colors(screen: &mut Screen, p: &Palette) {
    let mut table = default_color_table();
    for (i, t) in table.iter_mut().enumerate().take(16) {
        if let Some(c) = p.ansi(i as u8) {
            *t = rgb(c);
        }
    }
    let slot = |name: &str| p.slot(name).map(rgb);
    screen.colors.set_configured(
        table,
        &[
            (Dynamic::Foreground, slot("fg")),
            (Dynamic::Background, slot("bg")),
            (Dynamic::Cursor, slot("accent")),
            (Dynamic::CursorText, slot("accent_fg")),
            (Dynamic::SelectionBackground, slot("selection")),
            (Dynamic::SelectionForeground, slot("selection_fg")),
        ],
    );
}

/// Le premier des chemins possibles qui existe (MLG-598) : `~` développé,
/// relatif au dossier du shell, suffixe `:ligne[:colonne]` retiré si besoin.
pub fn resolve_path(candidates: &[String], cwd: Option<&Path>) -> Option<PathBuf> {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let expand = |raw: &str| -> Option<PathBuf> {
        let p = if raw == "~" {
            home.clone()?
        } else if let Some(rest) = raw.strip_prefix("~/") {
            home.as_ref()?.join(rest)
        } else {
            PathBuf::from(raw)
        };
        if p.is_absolute() {
            Some(p)
        } else {
            cwd.map(|d| d.join(p))
        }
    };
    candidates.iter().find_map(|c| {
        std::iter::once(c.as_str())
            .chain(hyprterm_vt::paths::strip_position(c))
            .filter_map(expand)
            .find(|p| p.exists())
    })
}

/// Montre `path` dans HyprFiles : un dossier ouvert, un fichier sélectionné
/// dans le sien ; sans HyprFiles, le gestionnaire de fichiers par défaut.
#[cfg(unix)]
fn show_in_files(path: &Path) {
    use std::process::{Command, Stdio};
    let files = ["hyprfiles", "hyprdesk-scout"]
        .into_iter()
        .find_map(|name| {
            std::env::var_os("PATH").and_then(|dirs| {
                std::env::split_paths(&dirs)
                    .map(|d| d.join(name))
                    .find(|p| p.is_file())
            })
        });
    let mut command = match files {
        Some(bin) => {
            let mut c = Command::new(bin);
            if path.is_dir() {
                c.arg("open").arg("--").arg(path);
            } else {
                c.arg("reveal").arg(path);
            }
            c
        }
        None => {
            let folder = if path.is_dir() {
                path
            } else {
                path.parent().unwrap_or(path)
            };
            let mut c = Command::new("xdg-open");
            c.arg(folder);
            c
        }
    };
    if let Ok(mut child) = command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    {
        // Recueilli à sa fin : pas de processus zombie.
        std::thread::spawn(move || child.wait());
    }
}

#[cfg(windows)]
fn show_in_files(path: &Path) {
    let _ = std::process::Command::new("explorer").arg(path).spawn();
}

/// Ouvre un lien avec l'application par défaut, détachée.
#[cfg(unix)]
fn open_url(url: &str) {
    use std::process::{Command, Stdio};
    // Seulement des adresses, jamais une option de xdg-open.
    if url.starts_with('-') {
        return;
    }
    let _ = Command::new("xdg-open")
        .arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
}

#[cfg(windows)]
fn open_url(url: &str) {
    use std::ptr::null;
    use std::ptr::null_mut;
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

    let Some((scheme, _)) = url.split_once(':') else {
        return;
    };
    // Les séquences OSC 8 peuvent venir d'un programme distant.
    if !["https", "http", "mailto"]
        .iter()
        .any(|allowed| scheme.eq_ignore_ascii_case(allowed))
        || url.chars().any(char::is_control)
    {
        return;
    }
    let address: Vec<_> = url.encode_utf16().chain([0]).collect();
    // SAFETY : l'adresse UTF-16 est terminée par NUL et aucun argument
    // n'est transmis à l'application associée.
    unsafe {
        ShellExecuteW(
            null_mut(),
            null(),
            address.as_ptr(),
            null(),
            null(),
            SW_SHOWNORMAL,
        );
    }
}

fn rgb(c: hyprdesk_theme_client::Color) -> u32 {
    (c.r as u32) << 16 | (c.g as u32) << 8 | c.b as u32
}

fn color(c: hyprdesk_theme_client::Color) -> Color {
    Color::from_rgba8(c.r, c.g, c.b, c.a as f32 / 255.0)
}

/// Thème du bureau, suivi en direct (hyprdesk-theme-client).
fn palette() -> impl Stream<Item = Message> {
    stream::channel(4, async |mut out| {
        let client = ThemeClient::new();
        let (tx, mut rx) = tokio::sync::watch::channel(None);
        let _watcher = client.subscribe(move |p| {
            let _ = tx.send(Some(p.clone()));
        });
        while rx.changed().await.is_ok() {
            let p = rx.borrow_and_update().clone();
            if let Some(p) = p
                && out.send(Message::Palette(Box::new(p))).await.is_err()
            {
                break;
            }
        }
    })
}

/// Colonnes que chaque moitié doit garder pour partager côte à côte.
const JOIN_MIN_COLUMNS: f32 = 40.0;

/// Côté où un onglet rejoint un panneau de `width` pixels : à droite si
/// les deux moitiés gardent assez de colonnes, sinon en bas.
fn join_side(width: f32, cell_width: usize) -> dock::Side {
    let cell = if cell_width == 0 {
        9.0
    } else {
        cell_width as f32
    };
    if (width - PANE_SPACING) / 2.0 / cell >= JOIN_MIN_COLUMNS {
        dock::Side::Right
    } else {
        dock::Side::Bottom
    }
}

#[cfg(test)]
mod join_tests {
    use super::*;
    use crate::dock::Side;

    fn win(ids: &[TermId]) -> Win {
        let mut w = Win::new(Tab::new(ids[0]));
        for id in &ids[1..] {
            w.tabs.push(Tab::new(*id));
        }
        w
    }

    /// Partager un onglet avec le courant : côte à côte s'il y a la place,
    /// sinon l'un sous l'autre.
    #[test]
    fn cote_choisi_par_la_place() {
        assert_eq!(join_side(900.0, 9), Side::Right);
        assert_eq!(join_side(600.0, 9), Side::Bottom);
        assert_eq!(join_side(900.0, 0), Side::Right);
    }

    /// L'onglet rejoint l'autre : un onglet de moins, l'onglet obtenu
    /// courant, la main sur le panneau venu.
    #[test]
    fn onglet_rejoint_le_courant() {
        let mut w = win(&[1, 2, 3]);
        assert!(w.join(0, 2, Side::Right));
        assert_eq!(w.tabs.len(), 2);
        assert_eq!(w.active, 1);
        let t = &w.tabs[1];
        assert_eq!(t.panes.len(), 2);
        assert_eq!(t.focused_term(), Some(1));
        let mut ids: Vec<_> = t.panes.iter().map(|(_, id)| *id).collect();
        ids.sort();
        assert_eq!(ids, vec![1, 3]);
        // Les autres onglets ne bougent pas.
        assert_eq!(w.tabs[0].focused_term(), Some(2));
        // Pas avec lui-même, ni hors des onglets.
        assert!(!w.join(1, 1, Side::Right));
        assert!(!w.join(0, 5, Side::Right));
    }

    /// Onglet tiré sur un autre (MLG-611) : le milieu le vise, le côté
    /// lointain l'échange, le côté proche ne fait rien.
    #[test]
    fn glisser_sur_un_onglet() {
        let mut w = win(&[1, 2, 3]);
        w.drag = Some(TabDrag {
            index: 0,
            out: false,
            pane: None,
            onto: None,
        });
        let d = |w: &Win| w.drag.unwrap();
        // Côté proche de l'onglet 1 : rien.
        w.drag_over(1, 10.0, 200.0);
        assert_eq!((d(&w).index, d(&w).onto), (0, None));
        // Milieu : visé.
        w.drag_over(1, 100.0, 200.0);
        assert_eq!((d(&w).index, d(&w).onto), (0, Some(1)));
        // Côté lointain : échange, plus de cible.
        w.drag_over(1, 190.0, 200.0);
        assert_eq!((d(&w).index, d(&w).onto), (1, None));
        assert_eq!(w.tabs[1].focused_term(), Some(1));
        assert_eq!(w.active, 1);
        // Sur lui-même : rien.
        w.drag_over(1, 100.0, 200.0);
        assert_eq!(d(&w).onto, None);
        // Vers la gauche : côté lointain = bord gauche.
        w.drag_over(0, 190.0, 200.0);
        assert_eq!(d(&w).index, 1);
        w.drag_over(0, 10.0, 200.0);
        assert_eq!(d(&w).index, 0);
    }

    /// Menu d'onglet : l'onglet cliqué bouge, l'onglet courant reste le
    /// même (MLG-610).
    #[test]
    fn deplacer_un_onglet_garde_le_courant() {
        let mut w = win(&[1, 2, 3]);
        w.active = 2;
        assert!(w.move_tab(0, 1));
        assert_eq!(w.tabs[1].focused_term(), Some(1));
        assert_eq!(w.tabs[w.active].focused_term(), Some(3));
        assert!(w.move_tab(1, 1));
        assert_eq!(w.tabs[2].focused_term(), Some(1));
        assert_eq!(w.tabs[w.active].focused_term(), Some(3));
        assert!(w.move_tab(1, -1));
        assert_eq!(w.tabs[w.active].focused_term(), Some(3));
        assert!(!w.move_tab(0, -1));
        assert!(!w.move_tab(2, 1));
    }
}

#[cfg(test)]
mod dnd_tests {
    use super::quoted_paths;
    use std::path::PathBuf;

    /// Fichiers lâchés (MLG-562) : chemins simples tels quels, les autres
    /// entre apostrophes, l'apostrophe échappée.
    #[test]
    fn dropped_paths_are_shell_quoted() {
        let paths = [
            PathBuf::from("/home/u/notes.txt"),
            PathBuf::from("/home/u/Mes documents/l'été.pdf"),
        ];
        assert_eq!(
            quoted_paths(&paths),
            "/home/u/notes.txt '/home/u/Mes documents/l'\\''été.pdf' "
        );
    }
}

#[cfg(test)]
mod path_tests {
    use super::resolve_path;

    /// Chemins sous la souris (MLG-598) : le premier qui existe, relatif au
    /// dossier du shell, suffixe de position retiré.
    #[test]
    fn premier_chemin_qui_existe() {
        let dir = std::env::temp_dir().join(format!("hyprterm-paths-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("src")).unwrap();
        std::fs::write(dir.join("src/app.rs"), b"").unwrap();
        let c = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        // Le plus long recollé n'existe pas : le morceau seul.
        let abs = dir.join("src/app.rs").display().to_string();
        assert_eq!(
            resolve_path(&c(&[&format!("{abs}suite"), &abs]), None),
            Some(dir.join("src/app.rs"))
        );
        // Relatif, avec :ligne:colonne.
        assert_eq!(
            resolve_path(&c(&["src/app.rs:12:5"]), Some(&dir)),
            Some(dir.join("src/app.rs"))
        );
        assert_eq!(resolve_path(&c(&["src/app.rs"]), None), None);
        assert_eq!(resolve_path(&c(&["nulle/part"]), Some(&dir)), None);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
