//! L'application (MLG-452) : un serveur, ses fenêtres, leurs onglets, leurs
//! panneaux. Les terminaux sont rangés à part (`terms`) ; un onglet ne tient
//! que leurs numéros, ce qui permet de le déplacer d'une fenêtre à l'autre.

use crate::complete::{self, Item, Query};
use crate::composition::{Composition, Node, Saved};
use crate::config::{self, Config, Profile, Store};
use crate::dock::{self, Drop};
use crate::finder::{Find, Finder};
use crate::history::{self, History};
use crate::hypr;
#[cfg(unix)]
use crate::ipc::{self, Server};
use crate::options::{self, Options};
use crate::picker::{Pick, Picker};
use crate::plugins::{self, Plugins};
use crate::prefs::{Pref, Prefs};
use crate::request::Request;
use crate::secrets::Secret;
use crate::shortcuts::{Action, Bound, Keymap};
use crate::term::{self, Effect, Term, TermId};
use crate::tint::Tint;
use hyprdesk_theme_client::{Palette, ThemeClient};
use hyprterm_plugin::Event;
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
pub const DEFAULT_SIZE: f32 = 16.0;

/// Hauteur de la barre des onglets (barre de titre).
pub const BAR_HEIGHT: f32 = 36.0;

/// Espace entre deux panneaux.
pub const PANE_SPACING: f32 = 2.0;

/// Police de ce nom. Les noms de police d'iced sont `&'static str` : chacun
/// n'est gardé qu'une fois.
fn font(name: &str) -> iced::Font {
    static NAMES: std::sync::Mutex<Vec<&'static str>> = std::sync::Mutex::new(Vec::new());
    let mut names = NAMES.lock().unwrap_or_else(|e| e.into_inner());
    let known = names.iter().find(|n| **n == name).copied();
    iced::Font::with_name(known.unwrap_or_else(|| {
        let n: &'static str = Box::leak(name.to_owned().into_boxed_str());
        names.push(n);
        n
    }))
}

/// Maj est enfoncée (Maj+clic dans le sélecteur). Tenu à part des messages : chaque message redessine les fenêtres.
static SHIFT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// Un bouton de la souris est enfoncé : sélection, séparation ou panneau
/// tirés ; le clavier ne suit pas la souris pendant un glisser.
static HELD: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn shift() -> bool {
    SHIFT.load(std::sync::atomic::Ordering::Relaxed)
}

/// Durée d'un message en bas de la fenêtre.
const NOTICE: Duration = Duration::from_secs(6);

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
    Request(ipc::Incoming),
    /// Commande à distance dont le mot de passe vient d'être relu.
    #[cfg(unix)]
    RemoteChecked(Vec<String>, ipc::Answering, Result<bool, String>),
    Output(TermId, Vec<u8>),
    Exited(TermId),
    /// La machine sort de veille : rien à changer, tout à redessiner.
    #[cfg(unix)]
    Awake,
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
    /// Le pointeur entre dans un panneau (MLG-727).
    PaneHovered(window::Id, Pane),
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
    /// Clic droit sur la poignée d'un panneau.
    PaneMenu(window::Id, TermId),
    /// Menu d'une poignée : ce panneau part à cette place, sinon dans une
    /// nouvelle fenêtre.
    MovePane(window::Id, TermId, Option<(window::Id, Drop)>),
    AppMenu(window::Id),
    CloseMenu(window::Id),
    /// Choix dans un menu : le menu se ferme, puis le message passe.
    Pick(window::Id, Box<Message>),
    Copy(String),
    Paste(TermId),
    Pasted(TermId, Option<String>),
    OpenUrl(String),
    /// Ctrl + clic sur le motif `n` d'un plugin, et le texte reconnu.
    Hint(TermId, usize, String),
    /// Une image animée de ce terminal passe à la suivante.
    Animate(TermId),
    /// Sélection faite à la souris, ou défaite.
    Selected(TermId, Option<String>),
    /// Appel d'un plugin.
    Plugin(hyprterm_plugin::Call),
    PluginAction(window::Id, String, String),
    /// Entrée `n` qu'un plugin a mise dans le menu contextuel.
    PluginMenu(TermId, String, usize),
    /// Une notification est finie : cliquée, elle ramène au terminal.
    Notified(TermId, bool),
    Find(window::Id, Find),
    Picker(window::Id, Pick),
    /// Mot de passe lu dans le trousseau, à écrire dans ce terminal.
    Secret(TermId, Result<Option<Secret>, String>),
    /// Préférences (MLG-453).
    Prefs(Pref),
    /// Un fichier de réglages ou un plugin a changé sur le disque.
    Reload,
    /// Le message de la fenêtre a assez duré.
    NoticeDone(window::Id, Instant),
    /// Touche utile à une barre ou une liste ouverte, même prise par un
    /// champ de texte.
    Overlay(window::Id, OverlayKey),
    /// Montrer ce chemin dans HyprFiles.
    ShowPath(PathBuf),
    DetachTab(window::Id, usize),
    MoveTabTo(window::Id, usize, window::Id),
    /// L'onglet (premier numéro) rejoint l'autre en panneau.
    JoinTab(window::Id, usize, usize),
    /// Menu d'onglet : teinte des terminaux de cet onglet (`None` : aucune).
    TintTab(window::Id, usize, Option<Tint>),
    /// Menu d'un terminal : sa teinte à lui.
    TintTerm(TermId, Option<Tint>),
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
    /// Entrée que personne n'a prise ; `true` : avec Maj.
    Enter(window::Id, bool),
    /// Connexion Wayland d'une fenêtre ouverte, pour les fichiers qu'on y
    /// lâche (MLG-562).
    DndReady(window::Id, Option<hyprdesk_dnd::Handles>),
    /// Glisser-déposer Wayland : fichiers lâchés sur une fenêtre.
    Dnd(hyprdesk_dnd::Event),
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

/// Touches du sélecteur et de la recherche.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OverlayKey {
    Escape,
    Up,
    Down,
    /// F3 ; `true` : Maj+F3.
    Next(bool),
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
        /// Terminal cliqué.
        term: TermId,
        /// Motif d'un plugin sous le clic : son rang et le texte.
        hint: Option<(usize, String)>,
        /// Entrées des plugins : (plugin, rang, libellé).
        plugins: Vec<(String, usize, String)>,
    },
    /// Menu d'un onglet, ouvert sans le rendre courant.
    Tab {
        index: usize,
        at: Point,
    },
    /// Menu de la poignée d'un panneau.
    Pane {
        term: TermId,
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
    /// Un terminal de l'onglet affiché avant l'appui : il revient à l'écran
    /// quand l'onglet tiré quitte la barre, pour être partagé.
    pub before: Option<TermId>,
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
    /// Barre de recherche ouverte.
    pub find: Option<Finder>,
    /// Sélecteur ouvert (palette, profils, trousseau).
    pub picker: Option<Picker>,
    /// Message passager, en bas.
    pub notice: Option<(String, Instant)>,
    /// Composition rouverte ou enregistrée ici : le nom proposé ensuite.
    pub layout: Option<String>,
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
            find: None,
            picker: None,
            notice: None,
            layout: None,
        }
    }

    pub fn tab(&self) -> Option<&Tab> {
        self.tabs.get(self.active)
    }

    fn tab_mut(&mut self) -> Option<&mut Tab> {
        self.tabs.get_mut(self.active)
    }

    /// Le pointeur entre dans `pane` : il prend le clavier si l'onglet en a
    /// plusieurs à l'écran et que rien d'autre ne le tient (menu,
    /// confirmation, sélecteur, recherche en cours de saisie, onglet tiré).
    /// Rend le terminal qui vient de prendre le clavier.
    fn follow_pointer(&mut self, pane: Pane) -> Option<TermId> {
        let busy = self.menu.is_some()
            || self.confirm.is_some()
            || self.picker.is_some()
            || self.drag.is_some()
            || self.find.as_ref().is_some_and(|f| f.typing);
        let t = self.tabs.get_mut(self.active).filter(|_| !busy)?;
        if t.focus == pane || t.panes.len() < 2 || t.panes.maximized().is_some() {
            return None;
        }
        let term = *t.panes.get(pane)?;
        t.focus = pane;
        Some(term)
    }

    /// Ouvre le menu de la poignée du panneau `id`, dessous et aligné à
    /// droite. Le panneau prend la main : les actions du menu portent sur
    /// le panneau courant.
    fn open_pane_menu(&mut self, id: TermId) {
        let body = self.body();
        let Some(t) = self.tab_mut() else {
            return;
        };
        let Some(p) = t.pane_of(id) else {
            return;
        };
        t.focus = p;
        let Some(r) = dock::regions(&t.panes, body, PANE_SPACING).get(&p).copied() else {
            return;
        };
        let at = Point::new(
            r.x + r.width - crate::ui::MENU_WIDTH - crate::ui::GRIP_MARGIN.1,
            BAR_HEIGHT + r.y + crate::ui::GRIP_MARGIN.0 + crate::ui::GRIP + 2.0,
        );
        self.menu = Some(Menu::Pane { term: id, at });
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
        let Some(pane) = self.tabs.get(into).map(|t| t.focus) else {
            return false;
        };
        self.join_at(i, into, pane, edge)
    }

    /// Comme [`Win::join`], sur le panneau `pane` de l'onglet `into`.
    fn join_at(&mut self, i: usize, into: usize, pane: Pane, edge: dock::Side) -> bool {
        if i == into || i >= self.tabs.len() || into >= self.tabs.len() {
            return false;
        }
        let (host, tab) = (&self.tabs[into], &self.tabs[i]);
        let moved = tab.focused_term();
        let Some(panes) = dock::graft(&host.panes, pane, edge, &tab.panes) else {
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

    /// L'onglet tiré quitte la barre : la fenêtre montre l'onglet qu'il peut
    /// partager, celui affiché avant l'appui, sinon son voisin. Seul, il
    /// reste affiché.
    fn drag_out(&mut self) {
        let Some(d) = &mut self.drag else {
            return;
        };
        d.out = true;
        d.onto = None;
        let (index, before) = (d.index, d.before);
        let host = before
            .and_then(|id| self.tabs.iter().position(|t| t.pane_of(id).is_some()))
            .filter(|k| *k != index)
            .or_else(|| (index + 1 < self.tabs.len()).then_some(index + 1))
            .or_else(|| index.checked_sub(1));
        if let Some(k) = host {
            self.select(k);
        }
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
        // Revenu dans la barre : il se montre de nouveau.
        if d.out && d.index < n {
            self.active = d.index;
        }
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
    /// Réglages (MLG-453) : leurs couches, et ce qui en vaut.
    pub store: Store,
    pub config: Config,
    /// Ce qui n'allait pas dans les réglages, montré dans les préférences.
    pub config_errors: Vec<String>,
    pub keymap: Keymap,
    pub plugins: Plugins,
    pub prefs: Option<Prefs>,
    /// Sélection de chaque terminal, pour les plugins.
    pub selections: HashMap<TermId, String>,
    /// Agrandissement du texte (Ctrl++, Ctrl+-), en plus de la taille du
    /// profil.
    zoom: f32,
    /// Commande en cours de chaque terminal, et son départ.
    started: HashMap<TermId, (String, Instant)>,
    pub chrome: Chrome,
    palette: Option<Palette>,
    /// Dernière fenêtre active (`--tab` y ouvre l'onglet).
    pub last: Option<window::Id>,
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

/// `translucent` : un profil laisse voir à travers son fond.
pub fn window_settings(translucent: bool) -> window::Settings {
    window::Settings {
        transparent: translucent,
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
        let store = Store::load(config::dir(), options::legacy_file().as_deref());
        let (config, config_errors) = store.config();
        let mut app = App {
            options: Options::from(&config),
            store,
            config,
            config_errors,
            keymap: Keymap::default(),
            plugins: Plugins::new(),
            prefs: None,
            selections: HashMap::new(),
            zoom: 0.0,
            started: HashMap::new(),
            #[cfg(unix)]
            server,
            terms: HashMap::new(),
            windows: BTreeMap::new(),
            next_term: 1,
            chrome: Chrome::default(),
            palette: None,
            last: None,
            scene: None,
            addresses: HashMap::new(),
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
        app.plugins.sync(&app.config.plugins);
        app.bind_keys();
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

    /// Réglages relus du disque : ce qui a changé s'applique aussitôt.
    pub fn reload(&mut self) {
        self.store = Store::load(config::dir(), options::legacy_file().as_deref());
        self.plugins.sync(&self.config.plugins);
        self.configure();
    }

    /// Applique les réglages tels qu'ils sont en mémoire.
    pub fn configure(&mut self) {
        let (config, errors) = self.store.config();
        self.options = Options::from(&config);
        self.config_errors = errors;
        self.config = config;
        self.plugins.apply(&self.config.plugins);
        self.bind_keys();
        self.recolor();
        if !self.options.completion {
            self.popup = None;
            self.typed = None;
        }
        if !self.options.ghost {
            self.ghost = None;
        }
    }

    fn bind_keys(&mut self) {
        let keys: Vec<_> = self
            .plugins
            .actions()
            .into_iter()
            .map(|(p, a, _, k)| (p, a, k))
            .collect();
        self.keymap = Keymap::new(&self.config.shortcuts, &keys);
    }

    /// Écrit les préférences et les applique.
    pub fn save_settings(&mut self) {
        let saved = self.store.save();
        self.configure();
        if let Err(e) = saved {
            self.config_errors
                .push(hyprdesk_i18n::tr!("réglages non enregistrés : {e}", e = e));
        }
    }

    pub fn profile_of(&self, t: &Term) -> &Profile {
        self.config.profile(Some(&t.profile))
    }

    /// Apparence d'un profil : la sienne, et pour le reste celle du thème.
    pub fn appearance(&self, p: &Profile) -> Appearance {
        let themed = self
            .palette
            .as_ref()
            .filter(|_| p.follow_theme)
            .and_then(|p| p.fonts.as_ref()?.size)
            .map(|s| s as f32);
        Appearance {
            font: font(p.font.as_deref().unwrap_or(DEFAULT_FONT)),
            size: (p.size.or(themed).unwrap_or(DEFAULT_SIZE) + self.zoom).clamp(6.0, 72.0),
            line_height: p.line_height,
            padding: p.padding,
            background_opacity: p.opacity,
        }
    }

    /// Couleurs du thème et des profils, reposées dans chaque terminal.
    fn recolor(&mut self) {
        for t in self.terms.values_mut() {
            let p = self.config.profile(Some(&t.profile));
            configure_colors(&mut t.screen, self.palette.as_ref(), p, t.tint);
        }
    }

    /// Teinte un terminal, ou lui rend les couleurs de son profil.
    fn set_tint(&mut self, id: TermId, tint: Option<Tint>) {
        if let Some(t) = self.terms.get_mut(&id) {
            t.tint = tint;
            let p = self.config.profile(Some(&t.profile));
            configure_colors(&mut t.screen, self.palette.as_ref(), p, tint);
        }
    }

    /// Teinte d'un onglet : celle de son panneau courant.
    pub fn tab_tint(&self, tab: &Tab) -> Option<Tint> {
        self.terms.get(&tab.focused_term()?)?.tint
    }

    /// Teintes des terminaux d'un onglet, chacune une fois, dans l'ordre où
    /// on les lit à l'écran.
    pub fn tab_tints(&self, tab: &Tab, body: Size) -> Vec<Tint> {
        distinct(
            tab.ordered(body)
                .into_iter()
                .filter_map(|p| self.terms.get(tab.panes.get(p)?)?.tint),
        )
    }

    /// Message passager en bas d'une fenêtre.
    pub fn notice(&mut self, w: window::Id, text: String) -> Task<Message> {
        let Some(win) = self.windows.get_mut(&w) else {
            return Task::none();
        };
        let now = Instant::now();
        win.notice = Some((text, now));
        Task::perform(tokio::time::sleep(NOTICE), move |()| {
            Message::NoticeDone(w, now)
        })
    }

    pub fn focused_term(&self, w: window::Id) -> Option<TermId> {
        self.windows.get(&w)?.tab()?.focused_term()
    }

    /// Ferme un terminal sans rien demander (commande à distance).
    #[cfg(unix)]
    pub fn close_term(&mut self, id: TermId) -> Task<Message> {
        match self.locate(id) {
            Some((w, tab, pane)) => self.remove_pane(w, tab, pane),
            None => Task::none(),
        }
    }

    /// Rend courants l'onglet et le panneau d'un terminal, dans sa fenêtre.
    pub fn select_term(&mut self, id: TermId) -> Option<window::Id> {
        let (w, i, pane) = self.locate(id)?;
        let win = self.windows.get_mut(&w).expect("fenêtre");
        win.select(i);
        let t = &mut win.tabs[i];
        if t.panes.maximized().is_some_and(|m| m != pane) {
            t.panes.maximize(pane);
        }
        t.focus = pane;
        Some(w)
    }

    /// Amène un terminal sous les yeux : sa fenêtre, son onglet, son panneau.
    pub fn show_term(&mut self, id: TermId) -> Task<Message> {
        let Some(w) = self.select_term(id) else {
            return Task::none();
        };
        let mut tasks = vec![window::gain_focus(w)];
        if let Some(a) = self.addresses.get(&w).cloned() {
            tasks.push(Task::future(hypr::focus(a)).discard());
        }
        Task::batch(tasks)
    }

    pub fn title(&self, id: window::Id) -> String {
        if self.prefs.as_ref().is_some_and(|p| p.window == id) {
            return hyprdesk_i18n::tr("Préférences de KTerm").into();
        }
        let Some(t) = self
            .windows
            .get(&id)
            .and_then(Win::tab)
            .and_then(Tab::focused_term)
            .and_then(|t| self.terms.get(&t))
        else {
            return "KTerm".into();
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
        let profile = self.config.profile(req.args.profile.as_deref());
        let cwd = cwd.or_else(|| profile.cwd.clone().filter(|d| d.is_dir()));
        let mut spec = if req.args.command.is_empty() && !profile.command.is_empty() {
            let mut own = req.clone();
            own.args.command = profile.command.iter().map(Into::into).collect();
            term::spawn_spec(&own, cwd, self.options.shell_integration)
        } else {
            term::spawn_spec(req, cwd, self.options.shell_integration)
        };
        // Le terminal d'où part une commande à distance.
        spec.env
            .push(("HYPRTERM_PANE".into(), id.to_string().into()));
        let mut t = Term::new(id, spec, profile, req.args.command.clone(), req.args.hold);
        configure_colors(&mut t.screen, self.palette.as_ref(), profile, None);
        self.terms.insert(id, t);
        id
    }

    /// Un terminal voisin : même profil que celui qui a la main.
    fn neighbor(&self, w: window::Id) -> Request {
        let mut r = Request::default();
        r.args.profile = self
            .focused_term(w)
            .and_then(|t| self.terms.get(&t))
            .map(|t| t.profile.clone());
        r
    }

    /// Dossier d'un terminal ouvert à côté de celui qui a la main : le sien,
    /// sauf si le profil demandé a son dossier de départ.
    fn beside(&self, w: window::Id, req: &Request) -> Option<PathBuf> {
        let own = req.args.profile.is_some()
            && self
                .config
                .profile(req.args.profile.as_deref())
                .cwd
                .is_some();
        if own { None } else { self.focused_cwd(w) }
    }

    /// Nouvel onglet juste après le courant, comme gnome-terminal.
    pub fn add_tab(&mut self, w: window::Id, req: &Request) -> Task<Message> {
        let cwd = self.beside(w, req);
        self.add_tab_in(w, req, cwd)
    }

    fn add_tab_in(&mut self, w: window::Id, req: &Request, cwd: Option<PathBuf>) -> Task<Message> {
        if !self.windows.contains_key(&w) {
            return Task::none();
        }
        let id = self.new_term(req, cwd);
        let win = self.windows.get_mut(&w).expect("fenêtre");
        let at = (win.active + 1).min(win.tabs.len());
        win.tabs.insert(at, Tab::new(id));
        win.select(at);
        Task::none()
    }

    /// Dossier du terminal qui a la main dans une fenêtre (un voisin s'y
    /// ouvre, comme dans gnome-terminal).
    fn focused_cwd(&self, win: window::Id) -> Option<PathBuf> {
        let t = self.windows.get(&win)?.tab()?.focused_term()?;
        self.terms.get(&t)?.cwd()
    }

    /// Une demande : nouvelle fenêtre, ou onglet de la dernière (`--tab`).
    pub fn open(&mut self, req: &Request) -> Task<Message> {
        if req.args.preferences {
            return self.open_prefs();
        }
        if let Some(name) = &req.args.layout {
            let into = self
                .last
                .filter(|w| req.args.tab && self.windows.contains_key(w));
            return self.open_layout(name, into, req);
        }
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
        self.show_window(Win::new(tab)).1
    }

    /// Ouvre une fenêtre déjà composée, à sa taille.
    fn show_window(&mut self, win: Win) -> (window::Id, Task<Message>) {
        let (id, task) = window::open(window::Settings {
            size: win.size,
            ..window_settings(self.translucent())
        });
        self.windows.insert(id, win);
        self.last = Some(id);
        // Dès l'ouverture : les fichiers lâchés sur la fenêtre (MLG-562).
        let task = task.then(|id| {
            window::run(id, |w| hyprdesk_dnd::handles(w))
                .map(move |handles| Message::DndReady(id, handles))
        });
        (id, task)
    }

    /// La fenêtre telle qu'elle est composée.
    pub fn composition(&self, w: window::Id) -> Option<Composition> {
        let win = self.windows.get(&w)?;
        let tabs = win
            .tabs
            .iter()
            .map(|t| {
                let zoomed = t.panes.maximized();
                Node::capture(&t.panes, &mut |p, id| {
                    Some(Saved {
                        focused: p == t.focus,
                        zoomed: zoomed == Some(p),
                        ..self.terms.get(id)?.saved()
                    })
                })
            })
            .collect::<Option<Vec<_>>>()?;
        Some(Composition {
            size: (!win.fullscreen).then_some([win.size.width, win.size.height]),
            active: win.active,
            tabs,
        })
    }

    /// Rouvre une composition : dans sa propre fenêtre, ou en onglets à la
    /// suite de ceux de `into`. `req` : d'où vient la demande (son
    /// environnement passe aux terminaux).
    pub fn open_layout(
        &mut self,
        name: &str,
        into: Option<window::Id>,
        req: &Request,
    ) -> Task<Message> {
        let c = match crate::composition::named(name) {
            Ok(c) => c,
            Err(e) => {
                // Sans fenêtre où le dire, une fenêtre ordinaire.
                let (w, task) = match into.or(self.last) {
                    Some(w) if self.windows.contains_key(&w) => (w, Task::none()),
                    _ => {
                        let id = self.new_term(req, None);
                        self.show_window(Win::new(Tab::new(id)))
                    }
                };
                return Task::batch([task, self.notice(w, e)]);
            }
        };
        let mut lost = Vec::new();
        let tabs: Vec<Tab> = c
            .tabs
            .iter()
            .map(|n| self.saved_tab(n, req, &mut lost))
            .collect();
        let (w, task) = match into {
            Some(w) => {
                let win = self.windows.get_mut(&w).expect("fenêtre");
                let first = win.tabs.len();
                win.tabs.extend(tabs);
                win.select(first + c.active);
                (w, window::gain_focus(w))
            }
            None => {
                let mut tabs = tabs.into_iter();
                let Some(first) = tabs.next() else {
                    return Task::none();
                };
                let mut win = Win::new(first);
                win.tabs.extend(tabs);
                win.select(c.active);
                win.layout = Some(name.to_owned());
                if let Some([width, height]) = c.size {
                    win.size = Size::new(width.clamp(360.0, 16384.0), height.clamp(200.0, 16384.0));
                }
                self.show_window(win)
            }
        };
        if lost.is_empty() {
            return task;
        }
        let text = hyprdesk_i18n::tr!("Introuvable : {l}", l = lost.join(", "));
        Task::batch([task, self.notice(w, text)])
    }

    /// Les terminaux d'une composition rouverte dont le panneau n'est pas à
    /// l'écran (autre onglet, panneau agrandi) partent sans attendre qu'on
    /// les montre, à la taille qu'ils auront, à peu près : elle se corrige à
    /// l'affichage. `g` : la grille d'un voisin, `id`, qui vient d'être
    /// mesurée.
    fn start_hidden(&mut self, id: TermId, g: GridSize) {
        let Some(win) = self.locate(id).and_then(|(w, ..)| self.windows.get(&w)) else {
            return;
        };
        let body = win.body();
        for (i, tab) in win.tabs.iter().enumerate() {
            let zoomed = tab.panes.maximized();
            if i == win.active && zoomed.is_none() {
                continue;
            }
            for (pane, r) in tab.panes.layout().pane_regions(PANE_SPACING, 50.0, body) {
                let shown = i == win.active && zoomed == Some(pane);
                if let Some(t) = tab.panes.get(pane).and_then(|id| self.terms.get_mut(id))
                    && t.waiting()
                    && !shown
                {
                    let size = if zoomed == Some(pane) { body } else { r.size() };
                    t.resize(GridSize {
                        columns: (size.width / g.metrics.cell_width).clamp(2.0, 1000.0) as u16,
                        lines: (size.height / g.metrics.cell_height).clamp(1.0, 1000.0) as u16,
                        ..g
                    });
                }
            }
        }
    }

    /// Un onglet d'une composition, ses terminaux lancés ; `lost` reçoit les
    /// dossiers et les profils qui n'existent plus.
    fn saved_tab(&mut self, node: &Node, req: &Request, lost: &mut Vec<String>) -> Tab {
        let (mut focus, mut zoomed) = (None, None);
        let config = node.configuration(&mut |s: &Saved| {
            let mut r = Request {
                env: req.env.clone(),
                cwd: std::env::home_dir().or_else(|| req.cwd.clone()),
                ..Request::default()
            };
            r.args.command = s.command.iter().map(Into::into).collect();
            r.args.hold = s.hold;
            r.args.profile = s.profile.clone();
            r.args.working_directory = s.cwd.clone().filter(|d| d.is_dir());
            let mut miss = |what: String| {
                if !lost.contains(&what) {
                    lost.push(what);
                }
            };
            if let Some(d) = s.cwd.as_ref().filter(|d| !d.is_dir()) {
                miss(d.display().to_string());
            }
            if let Some(p) = &s.profile
                && !self.config.profiles.contains_key(p)
            {
                miss(hyprdesk_i18n::tr!("profil « {p} »", p = p));
            }
            let id = self.new_term(&r, None);
            self.set_tint(id, s.tint);
            if s.focused {
                focus = Some(id);
            }
            if s.zoomed {
                zoomed = Some(id);
            }
            id
        });
        let panes = pane_grid::State::with_configuration(config);
        let first = *panes.iter().next().expect("panneau").0;
        let mut tab = Tab {
            panes,
            focus: first,
            activity: false,
            bell: false,
        };
        if let Some(p) = focus.and_then(|id| tab.pane_of(id)) {
            tab.focus = p;
        }
        if let Some(p) = zoomed.and_then(|id| tab.pane_of(id)) {
            tab.panes.maximize(p);
        }
        tab
    }

    fn translucent(&self) -> bool {
        self.config.profiles.values().any(|p| p.opacity < 1.0)
    }

    fn apply_palette(&mut self, p: &Palette) {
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
        self.palette = Some(p.clone());
        self.recolor();
    }

    /// Fenêtre, onglet et panneau d'un terminal.
    pub fn locate(&self, id: TermId) -> Option<(window::Id, usize, Pane)> {
        self.windows.iter().find_map(|(w, win)| {
            win.tabs
                .iter()
                .enumerate()
                .find_map(|(i, t)| t.pane_of(id).map(|p| (*w, i, p)))
        })
    }

    /// Le terminal s'en va, et tout ce qui le concerne.
    fn forget_term(&mut self, id: TermId) {
        crate::memoire::rendre();
        self.terms.remove(&id);
        self.selections.remove(&id);
        self.started.remove(&id);
        self.last_command.remove(&id);
        self.plugins.status.remove(&id);
        self.close_ghost(id);
        self.close_popup(id);
        for w in self.windows.values_mut() {
            if w.find.as_ref().is_some_and(|f| f.term == id) {
                w.find = None;
            }
        }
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
            self.forget_term(id);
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
            self.forget_term(*id);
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
        if !confirmed && self.config.confirm_close {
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
                    self.forget_term(id);
                }
                window::close(w)
            }
        }
    }

    pub fn split(&mut self, w: window::Id, axis: Option<Axis>, req: &Request) -> Task<Message> {
        if !self.windows.contains_key(&w) {
            return Task::none();
        }
        let cwd = self.beside(w, req);
        // Le panneau voisin est du même onglet : il en prend la teinte.
        let tint = self
            .windows
            .get(&w)
            .and_then(Win::tab)
            .and_then(|t| self.tab_tint(t));
        let id = self.new_term(req, cwd);
        self.set_tint(id, tint);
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

    /// Fenêtre HyprTerm sous le curseur et zone visée dedans. Dans sa propre
    /// fenêtre, un onglet ne vise que les bords des panneaux de l'onglet
    /// affiché (au milieu, il se détache) ; un panneau, tout sauf lui-même.
    fn drop_target(
        &self,
        from: window::Id,
        drag: TabDrag,
        at: Option<(f32, f32)>,
    ) -> Option<(window::Id, Drop)> {
        let (to, local) = self.under(at)?;
        let win = self.windows.get(&to)?;
        let own_tab = to == from && drag.pane.is_none();
        if own_tab && win.active == drag.index {
            return None;
        }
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
        if own_tab && !matches!(drop, Drop::Split(..)) {
            return None;
        }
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
    /// Dans sa propre fenêtre, il partage l'onglet affiché.
    fn dock(&mut self, from: window::Id, i: usize, to: window::Id, drop: Drop) -> Task<Message> {
        if from == to {
            if let Drop::Split(pane, edge) = drop
                && let Some(win) = self.windows.get_mut(&to)
            {
                win.dropping = None;
                win.join_at(i, win.active, pane, edge);
            }
            return Task::none();
        }
        if !self.windows.contains_key(&to) {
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

    pub fn act(&mut self, w: window::Id, a: Action) -> Task<Message> {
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
                let (r, cwd) = (self.neighbor(w), self.focused_cwd(w));
                return self.add_tab_in(w, &r, cwd);
            }
            NewWindow => {
                let (r, cwd) = (self.neighbor(w), self.focused_cwd(w));
                let id = self.new_term(&r, cwd);
                return self.open_window(Tab::new(id));
            }
            Split(axis) => {
                let r = self.beside_request(w);
                return self.split(w, Some(axis), &r);
            }
            SplitAuto => {
                let r = self.beside_request(w);
                return self.split(w, None, &r);
            }
            Palette => return self.open_palette(w),
            ChooseProfile => return self.open_profiles(w),
            SaveLayout => return self.open_save_layout(w),
            OpenLayout => return self.open_layouts(w),
            Preferences => return self.open_prefs(),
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
            FontBigger => self.zoom = (self.zoom + 1.0).min(60.0),
            FontSmaller => self.zoom = (self.zoom - 1.0).max(-30.0),
            FontReset => self.zoom = 0.0,
            ContextMenu => {
                let at = Point::new(
                    (win.size.width - crate::ui::MENU_WIDTH) / 2.0,
                    win.size.height / 4.0,
                );
                let Some(term) = focused else {
                    return Task::none();
                };
                win.menu = Some(Menu::Term {
                    at,
                    link: None,
                    path: None,
                    selection: self.selections.get(&term).cloned(),
                    term,
                    hint: None,
                    plugins: Vec::new(),
                });
                self.ask_menu(term);
            }
            NextTab | PrevTab | MoveTab(_) => {}
        }
        Task::none()
    }

    pub fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            #[cfg(unix)]
            Message::Request(ipc::Incoming::Open(r)) => return self.open(&r),
            #[cfg(unix)]
            Message::Request(ipc::Incoming::Remote {
                args,
                password,
                reply,
            }) => return self.remote_asked(args, password, reply),
            #[cfg(unix)]
            Message::RemoteChecked(args, reply, allowed) => {
                return self.remote_checked(args, reply, allowed);
            }
            Message::Output(id, bytes) => {
                let Some(t) = self.terms.get_mut(&id) else {
                    return Task::none();
                };
                let effects = t.output(&bytes);
                if self.config.profile(Some(&t.profile)).scroll_on_output {
                    t.screen.scrolled_by = 0;
                }
                let rings = self.config.profile(Some(&t.profile)).bell;
                let mut tasks = Vec::new();
                let place = self.locate(id);
                for e in effects {
                    match e {
                        Effect::Copy(text, false) => tasks.push(iced::clipboard::write(text)),
                        Effect::Copy(text, true) => {
                            tasks.push(iced::clipboard::write_primary(text))
                        }
                        Effect::Bell => {
                            if rings
                                && let Some((w, i, _)) = place
                                && let Some(win) = self.windows.get_mut(&w)
                                && (i != win.active || !win.focused)
                            {
                                win.tabs[i].bell = true;
                            }
                            self.plugin_event(Event::Bell, id);
                        }
                        Effect::Command(cmd) => {
                            self.started.insert(id, (cmd.clone(), Instant::now()));
                            tasks.push(self.note_command(id, &cmd, None));
                        }
                        Effect::Finished(status) => {
                            if let Some((command, at)) = self.started.remove(&id) {
                                self.plugin_event(
                                    |ctx| Event::CommandEnd {
                                        ctx,
                                        command,
                                        status,
                                        duration: at.elapsed(),
                                    },
                                    id,
                                );
                            }
                            // Introuvable : à ne plus proposer.
                            if status == Some(history::NOT_FOUND)
                                && let Some(cmd) = self.last_command.get(&id).cloned()
                            {
                                tasks.push(self.note_command(id, &cmd, status));
                            }
                        }
                        Effect::Title => self.plugin_event(Event::Title, id),
                        Effect::Cwd => self.plugin_event(Event::Cwd, id),
                        Effect::Password(true) => self.plugin_event(Event::Password, id),
                        // Le mot de passe a été donné : plus rien à offrir.
                        Effect::Password(false) => {
                            if let Some(s) = self.plugins.status.get_mut(&id) {
                                s.remove("keyring");
                            }
                        }
                    }
                }
                self.refresh_search(id);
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
            #[cfg(unix)]
            Message::Awake => {}
            Message::Exited(id) => {
                let Some(t) = self.terms.get_mut(&id) else {
                    return Task::none();
                };
                if t.hold {
                    t.exited = true;
                    return Task::none();
                }
                if let Some((w, tab, pane)) = self.locate(id) {
                    return self.remove_pane(w, tab, pane);
                }
                self.forget_term(id);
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
                self.start_hidden(id, g);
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
            Message::CloseRequested(w) if self.prefs.as_ref().is_some_and(|p| p.window == w) => {
                return window::close(w);
            }
            Message::CloseRequested(w) => return self.close(w, Closing::Window, false),
            Message::WindowClosed(w) => {
                crate::memoire::rendre();
                hyprdesk_dnd::unregister(w);
                self.addresses.remove(&w);
                if self.prefs.as_ref().is_some_and(|p| p.window == w) {
                    self.prefs = None;
                }
                if let Some(win) = self.windows.remove(&w) {
                    for id in win.terms() {
                        self.forget_term(id);
                    }
                }
                if self.windows.is_empty() && self.prefs.is_none() {
                    return iced::exit();
                }
            }
            Message::Do(w, a) => return self.act(w, a),
            Message::PaneClicked(w, p) => {
                self.popup = None;
                if let Some(win) = self.windows.get_mut(&w) {
                    win.menu = None;
                    if let Some(f) = &mut win.find {
                        f.typing = false;
                    }
                    if let Some(t) = win.tab_mut() {
                        t.focus = p;
                    }
                }
            }
            Message::PaneHovered(w, p) => {
                if self.config.focus_follows_mouse
                    && !HELD.load(std::sync::atomic::Ordering::Relaxed)
                    && let Some(win) = self.windows.get_mut(&w)
                    && let Some(term) = win.follow_pointer(p)
                    && self.popup.as_ref().is_some_and(|q| q.term != term)
                {
                    self.popup = None;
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
                    let before = win.tab().and_then(Tab::focused_term);
                    win.select(i);
                    win.drag = Some(TabDrag {
                        index: i,
                        out: false,
                        pane: None,
                        onto: None,
                        before,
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
                if let Some(win) = self.windows.get_mut(&w)
                    && win.drag.is_some_and(|d| d.pane.is_none())
                {
                    win.drag_out();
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
                            before: None,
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
                let hint = self
                    .terms
                    .get(&id)
                    .and_then(|t| self.plugins.hint_at(&t.screen, c.cell));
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
                        selection: c.selection.clone(),
                        term: id,
                        hint,
                        plugins: Vec::new(),
                    });
                }
                match c.selection {
                    Some(s) => self.selections.insert(id, s),
                    None => self.selections.remove(&id),
                };
                self.ask_menu(id);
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
            Message::PaneMenu(w, id) => {
                self.popup = None;
                if let Some(win) = self.windows.get_mut(&w) {
                    win.open_pane_menu(id);
                }
            }
            Message::MovePane(w, id, to) => return self.move_pane(w, id, to),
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
            // Un texte lâché se colle, avec les mêmes précautions.
            Message::Dnd(hyprdesk_dnd::Event::Text { window, at, text }) => {
                if let Some(id) = self.term_at(window, at) {
                    return self.update(Message::Pasted(id, Some(text)));
                }
            }
            Message::Dnd(_) => {}
            // Un lien vers un fichier d'ici se montre comme un chemin ; pas
            // sous Windows, où « explorer » lancerait un programme.
            Message::OpenUrl(url) => match crate::term::path_of_url(&url) {
                Some(path) if cfg!(unix) && path.exists() => show_in_files(&path),
                _ => open_url(&url),
            },
            Message::ShowPath(path) => show_in_files(&path),
            Message::Hint(id, n, text) => {
                if let Some(h) = self.plugins.hints.get(n) {
                    self.plugins.send(
                        &h.plugin,
                        Event::Hint(h.index, text, self.plugin_context(id)),
                    );
                }
            }
            Message::Animate(t) => {
                if let Some(t) = self.terms.get_mut(&t) {
                    t.screen.tick_animations(std::time::Instant::now());
                }
            }
            Message::Selected(id, text) => {
                match text {
                    Some(t) => self.selections.insert(id, t),
                    None => self.selections.remove(&id),
                };
            }
            Message::Plugin(c) => return self.plugin_call(c),
            Message::PluginAction(w, p, a) => return self.plugin_action(w, &p, &a),
            Message::PluginMenu(id, p, n) => {
                self.plugins
                    .send(&p, Event::MenuPick(n, self.plugin_context(id)));
            }
            Message::Notified(id, clicked) => {
                if clicked {
                    return self.show_term(id);
                }
            }
            Message::Find(w, m) => return self.find(w, m),
            Message::Picker(w, m) => return self.picker(w, m),
            Message::Secret(id, r) => return self.secret_read(id, r),
            Message::Prefs(m) => return self.pref(m),
            Message::Reload => self.reload(),
            Message::NoticeDone(w, at) => {
                if let Some(win) = self.windows.get_mut(&w)
                    && win.notice.as_ref().is_some_and(|(_, t)| *t == at)
                {
                    win.notice = None;
                }
            }
            Message::Overlay(w, k) => {
                let Some(win) = self.windows.get(&w) else {
                    return Task::none();
                };
                if win.picker.is_some() {
                    let m = match k {
                        OverlayKey::Escape => Pick::Close,
                        OverlayKey::Up => Pick::Up,
                        OverlayKey::Down => Pick::Down,
                        OverlayKey::Next(_) => return Task::none(),
                    };
                    return self.picker(w, m);
                }
                if win.find.as_ref().is_some_and(|f| f.typing) {
                    let m = match k {
                        OverlayKey::Escape => Find::Close,
                        OverlayKey::Up => Find::Older,
                        OverlayKey::Down => Find::Newer,
                        OverlayKey::Next(newer) => Find::Submit(newer),
                    };
                    return self.find(w, m);
                }
            }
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
            Message::TintTab(w, i, tint) => {
                let ids: Vec<TermId> = self
                    .windows
                    .get(&w)
                    .and_then(|win| win.tabs.get(i))
                    .map(|t| t.panes.iter().map(|(_, id)| *id).collect())
                    .unwrap_or_default();
                for id in ids {
                    self.set_tint(id, tint);
                }
            }
            Message::TintTerm(id, tint) => self.set_tint(id, tint),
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
                return self.update(Message::Overlay(w, OverlayKey::Escape));
            }
            Message::Enter(w, shift) => {
                if let Some(win) = self.windows.get(&w)
                    && win.confirm.is_none()
                {
                    if win.picker.is_some() {
                        return self.picker(w, Pick::Accept(None, shift));
                    }
                    if win.find.as_ref().is_some_and(|f| f.typing) {
                        return self.find(w, Find::Submit(shift));
                    }
                }
                if self.windows.get(&w).is_some_and(|w| w.confirm.is_some()) {
                    return self.update(Message::Confirm(w, true));
                }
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

    /// Les plugins qui ont des entrées de menu les donnent pour ce terminal.
    fn ask_menu(&self, id: TermId) {
        for p in self.plugins.having(|m| m.menu) {
            self.plugins.send(&p, Event::Menu(self.plugin_context(id)));
        }
    }

    /// Même profil que le terminal partagé ; son dossier aussi, même si le
    /// profil en a un de départ.
    fn beside_request(&self, w: window::Id) -> Request {
        let mut r = self.neighbor(w);
        r.args.working_directory = self.focused_cwd(w);
        r
    }

    /// Écrit un mot de passe du trousseau dans un terminal, s'il en attend
    /// un : ailleurs, il s'afficherait.
    fn secret_read(&mut self, id: TermId, r: Result<Option<Secret>, String>) -> Task<Message> {
        let Some((w, ..)) = self.locate(id) else {
            return Task::none();
        };
        let Some(t) = self.terms.get_mut(&id) else {
            return Task::none();
        };
        let refused = match r {
            Ok(Some(s)) if s.expose().contains(['\r', '\n']) => {
                hyprdesk_i18n::tr("Ce mot de passe tient sur plusieurs lignes").to_owned()
            }
            Ok(Some(s)) if t.hides_input() => {
                t.input(s.expose().as_bytes());
                t.input(b"\r");
                return Task::none();
            }
            Ok(Some(_)) => {
                hyprdesk_i18n::tr("Aucun mot de passe n'est attendu ici : il se serait affiché")
                    .to_owned()
            }
            Ok(None) => hyprdesk_i18n::tr("Cette entrée n'est plus dans le trousseau").to_owned(),
            Err(e) => e,
        };
        self.notice(w, refused)
    }

    /// Touche d'un raccourci de l'application ou d'un plugin.
    pub fn shortcut(
        &self,
        w: window::Id,
        key: &iced::keyboard::Key,
        physical: iced::keyboard::key::Physical,
        m: iced::keyboard::Modifiers,
    ) -> Option<Message> {
        Some(match self.keymap.find(key, physical, m)? {
            Bound::Action(a) => Message::Do(w, a),
            Bound::Plugin(p, a) => Message::PluginAction(w, p, a),
        })
    }

    pub fn view(&self, id: window::Id) -> Element<'_, Message> {
        if let Some(p) = self.prefs.as_ref().filter(|p| p.window == id) {
            return crate::prefs::view(self, p);
        }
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
        #[cfg(unix)]
        subs.push(Subscription::run(crate::veille::subscription));
        subs.push(Subscription::run(hyprdesk_dnd::events).map(Message::Dnd));
        subs.push(Subscription::run(plugins::calls));
        subs.push(Subscription::run(watch));
        if self.prefs.as_ref().is_some_and(|p| p.recording.is_some()) {
            subs.push(event::listen_with(crate::prefs::record));
        }
        // Un onglet tiré hors de sa barre : le curseur est suivi par Hyprland.
        if self.scene.is_some() && self.dragged_out().is_some() {
            subs.push(iced::time::every(Duration::from_millis(33)).map(|_| Message::DragTick));
        }
        #[cfg(unix)]
        if let Some(s) = &self.server {
            subs.push(Subscription::run_with(s.clone(), ipc::subscription).map(Message::Request));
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

/// Réglages et plugins surveillés sur le disque : un message seulement quand
/// quelque chose a changé.
fn watch() -> impl Stream<Item = Message> {
    stream::channel(1, async |mut out| {
        let mut seen = plugins::stamp();
        loop {
            tokio::time::sleep(Duration::from_secs(1)).await;
            let now = tokio::task::spawn_blocking(plugins::stamp)
                .await
                .unwrap_or_default();
            if now != seen {
                seen = now;
                if out.send(Message::Reload).await.is_err() {
                    return;
                }
            }
        }
    })
}

fn events(e: iced::Event, status: event::Status, id: window::Id) -> Option<Message> {
    use iced::keyboard::{self, key::Named};
    use iced::{Event, mouse};
    match e {
        Event::Keyboard(keyboard::Event::ModifiersChanged(m)) => {
            SHIFT.store(m.shift(), std::sync::atomic::Ordering::Relaxed);
            None
        }
        Event::Window(window::Event::Focused) => Some(Message::WindowFocus(id, true)),
        Event::Window(window::Event::Unfocused) => Some(Message::WindowFocus(id, false)),
        Event::Window(window::Event::Opened { size, .. } | window::Event::Resized(size)) => {
            Some(Message::WindowSize(id, size))
        }
        Event::Mouse(mouse::Event::ButtonPressed(_)) => {
            HELD.store(true, std::sync::atomic::Ordering::Relaxed);
            None
        }
        Event::Mouse(mouse::Event::ButtonReleased(b)) => {
            HELD.store(false, std::sync::atomic::Ordering::Relaxed);
            (b == mouse::Button::Left).then_some(Message::Release(id))
        }
        Event::Keyboard(keyboard::Event::KeyPressed {
            key: keyboard::Key::Named(n),
            modifiers,
            ..
        }) => match n {
            Named::Escape if status == event::Status::Ignored => Some(Message::Escape(id)),
            Named::Enter if status == event::Status::Ignored => {
                Some(Message::Enter(id, modifiers.shift()))
            }
            Named::Escape => Some(Message::Overlay(id, OverlayKey::Escape)),
            Named::ArrowUp => Some(Message::Overlay(id, OverlayKey::Up)),
            Named::ArrowDown => Some(Message::Overlay(id, OverlayKey::Down)),
            Named::F3 => Some(Message::Overlay(id, OverlayKey::Next(modifiers.shift()))),
            _ => None,
        },
        _ => None,
    }
}

/// Couleurs d'un écran : 16 couleurs ANSI, texte, fond, curseur, sélection.
/// Celles du thème du bureau si le profil le suit, puis celles du profil ;
/// la teinte du terminal se mêle au fond obtenu.
fn configure_colors(
    screen: &mut Screen,
    theme: Option<&Palette>,
    profile: &Profile,
    tint: Option<Tint>,
) {
    let theme = theme.filter(|_| profile.follow_theme);
    let mut table = default_color_table();
    for (i, t) in table.iter_mut().enumerate().take(16) {
        if let Some(c) = theme.and_then(|p| p.ansi(i as u8)) {
            *t = rgb(c);
        }
        if let Some(c) = profile.ansi.get(i) {
            *t = *c;
        }
    }
    let slot = |name: &str| theme.and_then(|p| p.slot(name)).map(rgb);
    let background = profile.background.or(slot("bg"));
    let background = match tint {
        Some(t) => Some(t.over(background.unwrap_or(0))),
        None => background,
    };
    screen.colors.set_configured(
        table,
        &[
            (Dynamic::Foreground, profile.foreground.or(slot("fg"))),
            (Dynamic::Background, background),
            (Dynamic::Cursor, profile.cursor_color.or(slot("accent"))),
            (
                Dynamic::CursorText,
                slot("accent_fg").filter(|_| profile.cursor_color.is_none()),
            ),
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
    let files = ["hyprfiles", "kinesis-scout", "hyprdesk-scout"]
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
pub fn open_url(url: &str) {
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
pub fn open_url(url: &str) {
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

/// Chaque teinte une fois, à sa première place.
fn distinct(tints: impl Iterator<Item = Tint>) -> Vec<Tint> {
    let mut seen = Vec::new();
    for t in tints {
        if !seen.contains(&t) {
            seen.push(t);
        }
    }
    seen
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
mod tint_tests {
    use super::*;

    /// Trait de l'onglet : une teinte partagée par deux terminaux n'y est
    /// qu'une fois.
    #[test]
    fn teintes_d_un_onglet() {
        let v = [Tint::Red, Tint::Blue, Tint::Red];
        assert_eq!(distinct(v.into_iter()), [Tint::Red, Tint::Blue]);
    }

    /// La teinte se mêle au fond du profil, sans toucher au texte ; retirée,
    /// elle rend le fond du profil.
    #[test]
    fn teindre_puis_retirer() {
        let mut screen = Screen::new(2, 10, 0);
        let profile = Profile {
            background: Some(0x101014),
            foreground: Some(0xe0e0e0),
            ..Store::load(None, None).config().0.profile(None).clone()
        };
        configure_colors(&mut screen, None, &profile, Some(Tint::Blue));
        assert_eq!(screen.colors.background(), Tint::Blue.over(0x101014));
        assert_ne!(screen.colors.background(), 0x101014);
        assert_eq!(screen.colors.foreground(), 0xe0e0e0);
        configure_colors(&mut screen, None, &profile, None);
        assert_eq!(screen.colors.background(), 0x101014);
        // Sans fond réglé, c'est le noir par défaut qui est teinté.
        let bare = Profile {
            background: None,
            ..profile
        };
        configure_colors(&mut screen, None, &bare, Some(Tint::Red));
        assert_eq!(screen.colors.background(), Tint::Red.over(0));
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

    /// Le clavier suit la souris d'un panneau à l'autre, sauf quand un
    /// menu, la recherche en saisie ou l'agrandissement le retiennent
    /// (MLG-727).
    #[test]
    fn le_clavier_suit_la_souris() {
        let mut w = win(&[1]);
        let t = w.tab_mut().unwrap();
        let first = t.focus;
        let (second, _) = t.panes.split(Axis::Vertical, first, 2).unwrap();
        assert_eq!(w.follow_pointer(second), Some(2));
        assert_eq!(w.tab().unwrap().focused_term(), Some(2));
        // Déjà le sien : rien à faire.
        assert_eq!(w.follow_pointer(second), None);
        w.menu = Some(Menu::App { at: Point::ORIGIN });
        assert_eq!(w.follow_pointer(first), None);
        w.menu = None;
        w.tab_mut().unwrap().panes.maximize(second);
        assert_eq!(w.follow_pointer(first), None);
        w.tab_mut().unwrap().panes.restore();
        assert_eq!(w.follow_pointer(first), Some(1));
        assert_eq!(w.tab().unwrap().focused_term(), Some(1));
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
            before: None,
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

    /// Onglet tiré sur le terminal de sa fenêtre : l'onglet affiché avant
    /// l'appui revient à l'écran et se partage du côté visé.
    #[test]
    fn glisser_sur_le_terminal_partage() {
        let drag = |index, before| {
            Some(TabDrag {
                index,
                out: false,
                pane: None,
                onto: None,
                before,
            })
        };
        // L'onglet 3 est pris alors que le premier était affiché.
        let mut w = win(&[1, 2, 3]);
        w.select(2);
        w.drag = drag(2, Some(1));
        w.drag_out();
        assert!(w.drag.unwrap().out);
        assert_eq!(w.active, 0);
        // Revenu sur son onglet : c'est lui qu'on voit.
        w.drag_over(2, 100.0, 200.0);
        assert!(!w.drag.unwrap().out);
        assert_eq!(w.active, 2);
        // Relâché à gauche du terminal 1 : les deux côte à côte, lui devant.
        w.drag_out();
        let pane = w.tabs[0].focus;
        assert!(w.join_at(2, w.active, pane, Side::Left));
        assert_eq!((w.tabs.len(), w.active), (2, 0));
        let t = &w.tabs[0];
        assert_eq!(t.focused_term(), Some(3));
        let order: Vec<_> = t
            .ordered(w.body())
            .into_iter()
            .map(|p| *t.panes.get(p).unwrap())
            .collect();
        assert_eq!(order, vec![3, 1]);

        // Déjà affiché à l'appui : son voisin de droite, sinon de gauche.
        let mut w = win(&[1, 2, 3]);
        w.select(1);
        w.drag = drag(1, Some(2));
        w.drag_out();
        assert_eq!(w.active, 2);
        w.drag = drag(2, Some(3));
        w.drag_out();
        assert_eq!(w.active, 1);
        // Seul : rien d'autre à montrer.
        let mut w = win(&[1]);
        w.drag = drag(0, Some(1));
        w.drag_out();
        assert_eq!(w.active, 0);
    }

    /// Clic droit sur une poignée (MLG-866) : le menu porte sur ce
    /// panneau, qui prend la main, et s'ouvre sous elle.
    #[test]
    fn menu_d_une_poignee() {
        let mut w = win(&[1]);
        let t = w.tab_mut().unwrap();
        let first = t.focus;
        t.panes.split(Axis::Vertical, first, 2).unwrap();
        w.open_pane_menu(2);
        assert_eq!(w.tab().unwrap().focused_term(), Some(2));
        let Some(Menu::Pane { term: 2, at }) = w.menu else {
            panic!("{:?}", w.menu);
        };
        assert!(at.x > 450.0 && at.x + crate::ui::MENU_WIDTH < 900.0);
        assert!(at.y > BAR_HEIGHT && at.y < BAR_HEIGHT + 40.0);
        // Un terminal d'un autre onglet : rien.
        w.menu = None;
        w.open_pane_menu(7);
        assert!(w.menu.is_none());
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
