//! Écran « Espaces de travail » (`hyprdesk overview`, SUPER+Tab) : chaque
//! workspace en carte, ses fenêtres en minimap à leur place réelle. Une
//! fenêtre se glisse d'un espace à l'autre ; un clic l'affiche ; Entrée ouvre
//! l'espace choisi, Échap referme ; double-clic sur un titre : renomme
//! l'espace pour la session ; « + Nouvel espace » en crée un.

use std::time::Instant;

use iced::widget::{Space, button, column, container, mouse_area, row, stack, text, text_input};
use iced::window::Id;
use iced::{
    Alignment, Background, Border, Color, Element, Length, Point, Rectangle, Shadow, Size, Task,
    Vector, keyboard,
};
use iced_layershell::reexport::{
    Anchor as LsAnchor, KeyboardInteractivity, Layer, NewLayerShellSettings, OutputOption,
};

use super::{App, Fade, IconImg, Msg, color};
use crate::config::MAX_WORKSPACES;

pub const NAMESPACE: &str = "hyprdesk-overview";

/// Grille : cartes bornées, centrées sous le titre.
const CARD_MAX_W: f32 = 620.0;
const CARD_MAX_H: f32 = 380.0;
const GAP: f32 = 18.0;
const MARGIN: f32 = 40.0;
const TITLE_H: f32 = 72.0;
const HINTS_H: f32 = 64.0;
/// Rangée d'astuce au-dessus de l'aide (HIG DAT-07), réservée tant qu'elle est là.
const TIP_H: f32 = 48.0;
/// Distance au-delà de laquelle la fenêtre saisie suit le curseur en
/// pastille (HIG DAT-19) ; le clic reste distingué au seuil commun
/// (`super::DRAG_THRESHOLD`), au relâchement.
const DRAG_IMAGE_THRESHOLD: f32 = 3.0;
/// Opacité propre de la pastille glissée (HIG DAT-16) : translucide, le
/// contenu dessous reste lisible.
const DRAG_IMAGE_OPACITY: f32 = 0.72;

/// Champ de saisie du renommage (un seul à la fois).
const RENAME_ID: &str = "hyprdesk-overview-rename";

pub struct Overview {
    pub win: Id,
    /// Écran où l'écran s'affiche (celui qui a le focus à l'ouverture).
    pub monitor: String,
    /// Carte choisie au clavier (Entrée l'ouvre).
    pub selected: usize,
    /// Saisie en cours : carte et texte.
    pub renaming: Option<(usize, String)>,
    /// Le renommage est parti : le champ reste ouvert jusqu'au résultat
    /// (Hyprland peut tarder ; l'échec ne doit pas passer inaperçu).
    pub renaming_pending: bool,
    /// Pressé dans une carte : fenêtre saisie ou simple clic, origine.
    pub press: Option<Press>,
    /// Dernier clic sur un titre (double-clic : renommer).
    last_title: Option<(usize, Instant)>,
    pub visibility: Fade,
    /// Astuce de cette ouverture (HIG DAT-07).
    pub tip: Option<&'static crate::tips::Tip>,
    /// Dernier déplacement déposé, à annuler (HIG DAT-12) : il prend la
    /// place de l'astuce au-dessus de l'aide.
    pub undo: Option<MoveUndo>,
}

/// Fenêtre déposée sur un autre espace : de quoi la ramener.
#[derive(Debug, Clone, PartialEq)]
pub struct MoveUndo {
    pub address: String,
    /// Nom affiché : titre de la fenêtre, sinon sa classe.
    pub name: String,
    pub from: String,
    pub to: String,
}

/// Pressé dans une carte : fenêtre saisie (glisser-déposer d'un espace à
/// l'autre) ou simple clic, avec l'origine du pressé.
#[derive(Debug, Clone)]
pub struct Press {
    pub card: usize,
    /// Fenêtre sous le curseur à la saisie (`None` : le fond de la carte).
    pub window: Option<Win>,
    pub start: Point,
    /// Le titre (double-clic de renommage), pas la minimap.
    pub title: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Win {
    pub address: String,
    pub class: String,
    pub title: String,
}

/// Ce que vise un clic droit dans une carte de l'aperçu.
#[derive(Debug, PartialEq)]
enum Aim {
    Window(Win),
    Space,
}

#[derive(Debug, Clone)]
pub enum OMsg {
    /// Géométries relues : minimaps à jour (écran d'organisation et
    /// miniatures de la barre).
    Geos(Vec<crate::hypr::WindowGeo>),
    /// Pressé dans une carte : (carte, sur le titre).
    Grab(usize, bool),
    /// Clic droit dans une carte : menu de la fenêtre sous le curseur (HIG
    /// MENU-06), sinon de l'espace (HIG ENT-07).
    Context(usize),
    /// Clic droit sur le titre ou la marge d'une carte : menu de l'espace
    /// (HIG ENT-07) ; une fenêtre sous le curseur rend la main à `Context`.
    CardContext(usize),
    /// Une carte est cliquée : afficher ce workspace.
    Pick(String),
    /// Titre pressé deux fois : renommer l'espace.
    RenameStart(usize),
    RenameDraft(String),
    RenameSubmit,
    /// Réponse du renommage : Ok, ou l'erreur à afficher.
    RenameDone(Result<(), String>),
    /// Le champ de renommage vient d'apparaître : il prend le focus.
    RenameFocus,
    /// Espace après le dernier existant.
    NewWorkspace,
    /// Astuce refermée.
    TipClose,
    /// « Annuler » : la dernière fenêtre déposée revient à son espace.
    Undo,
    /// Bulle d'annulation refermée.
    UndoClose,
}

/// Une carte, données tirées de l'état Hyprland courant.
#[derive(Clone, Debug)]
pub struct WsCard {
    pub name: String,
    /// Ce qu'on montre de lui.
    pub label: String,
    pub monitor: String,
    pub active: bool,
    pub id: i64,
}

impl Overview {
    pub(super) fn animating(&self, now: Instant) -> bool {
        !self.visibility.done(now)
    }

    /// Écran vierge : aperçu et tests le posent avec leur fondu.
    pub(super) fn new(win: Id, monitor: String, visibility: Fade) -> Self {
        Overview {
            win,
            monitor,
            selected: 0,
            renaming: None,
            renaming_pending: false,
            press: None,
            last_title: None,
            visibility,
            tip: None,
            undo: None,
        }
    }
}

impl App {
    /// Ouvre l'écran sur l'écran qui a le focus.
    pub(super) fn open_overview(&mut self) -> Task<Msg> {
        let monitor = self
            .monitors
            .iter()
            .find(|m| m.focused)
            .or_else(|| self.monitors.first())
            .map(|m| m.name.clone())
            .unwrap_or_default();
        let win = Id::unique();
        let now = Instant::now();
        self.overview = Some(Overview::new(
            win,
            monitor.clone(),
            Fade {
                from: 0.0,
                to: 1.0,
                start: now,
                dur: self.bar_duration(180),
            },
        ));
        // Astuce du glisser seulement s'il y a de quoi glisser : deux espaces
        // au moins et une fenêtre (HIG DAT-07, éligibilité).
        let utile = self.workspaces.len() >= 2 && self.workspaces.iter().any(|w| w.windows > 0);
        let (tip, tip_saved) = if utile {
            self.take_tip(crate::tips::Surface::Overview)
        } else {
            (None, Task::none())
        };
        if let Some(o) = self.overview.as_mut() {
            o.tip = tip;
        }
        let output = if monitor.is_empty() {
            OutputOption::Active
        } else {
            OutputOption::OutputName(monitor)
        };
        Task::batch([
            tip_saved,
            Task::done(Msg::NewLayerShell {
                settings: NewLayerShellSettings {
                    // Plein écran, par-dessus tout (calque overlay) : il
                    // ignore les zones réservées, la barre comprise.
                    size: Some((0, 0)),
                    layer: Layer::Overlay,
                    anchor: LsAnchor::Top | LsAnchor::Bottom | LsAnchor::Left | LsAnchor::Right,
                    exclusive_zone: Some(-1),
                    keyboard_interactivity: KeyboardInteractivity::Exclusive,
                    output_option: output,
                    namespace: Some(NAMESPACE.into()),
                    ..Default::default()
                },
                id: win,
            }),
            Task::perform(crate::hypr::window_geometries_async(), |l| {
                Msg::Overview(OMsg::Geos(l))
            }),
            Task::done(Msg::Frame),
        ])
    }

    pub(super) fn close_overview(&mut self) -> Task<Msg> {
        let duration = self.bar_duration(120);
        if duration.is_zero() {
            return self.destroy_overview();
        }
        if let Some(o) = self.overview.as_mut() {
            let now = Instant::now();
            o.visibility = Fade {
                from: o.visibility.value(now),
                to: 0.0,
                start: now,
                dur: duration,
            };
        }
        Task::done(Msg::Frame)
    }

    pub(super) fn destroy_overview(&mut self) -> Task<Msg> {
        // Le menu d'une de ses fenêtres part avec l'aperçu (HIG MENU-06).
        let on_it = self
            .overview
            .as_ref()
            .zip(self.icon_menu.as_ref())
            .is_some_and(|(o, m)| m.desk == o.win);
        let menu = if on_it {
            self.close_icon_menu()
        } else {
            Task::none()
        };
        match self.overview.take() {
            Some(o) => Task::batch([menu, iced::window::close(o.win)]),
            None => menu,
        }
    }

    /// Solde le fondu d'entrée/sortie : fermé à la fin de la sortie.
    pub(super) fn overview_frame(&mut self) -> Task<Msg> {
        let now = Instant::now();
        let still = self.bar_duration(180).is_zero();
        if self
            .overview
            .as_ref()
            .is_some_and(|o| o.visibility.to == 0.0 && (still || o.visibility.done(now)))
        {
            return self.destroy_overview();
        }
        Task::none()
    }

    /// L'écran de la vue et le nombre de ses workspaces, s'il compte les siens.
    fn overview_space(&self) -> Option<(String, u32)> {
        let screen = &self.overview.as_ref()?.monitor;
        let space = self.space_on(screen)?;
        Some((screen.clone(), space.count()))
    }

    /// Cartes de l'écran : les workspaces de tous les écrans, dans l'ordre.
    pub(super) fn overview_cards(&self) -> Vec<WsCard> {
        self.workspaces
            .iter()
            .map(|w| WsCard {
                name: w.name.clone(),
                label: w.label(),
                monitor: w.monitor.clone(),
                active: self
                    .monitors
                    .iter()
                    .any(|m| m.name == w.monitor && m.workspace == w.name),
                id: w.id,
            })
            .collect()
    }

    /// Cartes avec leur rectangle à l'écran : une seule définition pour la
    /// vue et pour la détection du dépôt d'une fenêtre glissée.
    /// Bas réservé : l'aide, plus l'astuce tant qu'elle est là.
    fn overview_hints_h(&self) -> f32 {
        HINTS_H
            + if self
                .overview
                .as_ref()
                .is_some_and(|o| o.tip.is_some() || o.undo.is_some())
            {
                TIP_H
            } else {
                0.0
            }
    }

    fn overview_layout(&self, surface: Size) -> Vec<(Rectangle, WsCard)> {
        let cards = self.overview_cards();
        let n = cards.len();
        if n == 0 {
            return Vec::new();
        }
        let cols = (n as f32).sqrt().ceil() as usize;
        let rows = n.div_ceil(cols);
        let (top, bottom) = self.overview_insets();
        let avail_w = (surface.width - 2.0 * MARGIN).max(120.0);
        let hints_h = self.overview_hints_h();
        let avail_h = (surface.height - top - bottom - TITLE_H - hints_h - 2.0 * MARGIN).max(120.0);
        let cw = ((avail_w - GAP * (cols as f32 - 1.0)) / cols as f32).min(CARD_MAX_W);
        let ch = ((avail_h - GAP * (rows as f32 - 1.0)) / rows as f32).min(CARD_MAX_H);
        let grid_w = cw * cols as f32 + GAP * (cols as f32 - 1.0);
        let grid_h = ch * rows as f32 + GAP * (rows as f32 - 1.0);
        let x0 = ((surface.width - grid_w) / 2.0).max(MARGIN);
        let y0 = top
            + TITLE_H
            + ((surface.height - top - bottom - TITLE_H - hints_h - grid_h) / 2.0)
                .max(MARGIN / 2.0);
        cards
            .into_iter()
            .enumerate()
            .map(|(i, c)| {
                let (col, row) = (i % cols, i / cols);
                (
                    Rectangle::new(
                        Point::new(x0 + (cw + GAP) * col as f32, y0 + (ch + GAP) * row as f32),
                        Size::new(cw, ch),
                    ),
                    c,
                )
            })
            .collect()
    }

    /// Taille de la surface (relue à chaque `Resized`, l'écran sinon).
    /// Zones réservées de l'écran (barre, dock), en haut et en bas : le
    /// calque couvre tout l'écran, le titre et les aides se posent en dehors
    /// pour ne pas chevaucher l'horloge de la barre ni le dock.
    fn overview_insets(&self) -> (f32, f32) {
        self.overview
            .as_ref()
            .and_then(|o| self.monitors.iter().find(|m| m.name == o.monitor))
            .map(|m| (m.reserved.1.max(0.0), m.reserved.3.max(0.0)))
            .unwrap_or_default()
    }

    fn overview_surface(&self, o: &Overview) -> Size {
        self.sizes
            .get(&o.win)
            .copied()
            .or_else(|| {
                self.monitors
                    .iter()
                    .find(|m| m.name == o.monitor)
                    .map(|m| Size::new(m.width as f32, m.height as f32))
            })
            .unwrap_or(Size::new(1280.0, 800.0))
    }

    /// Fenêtres d'un espace, normalisées 0..1 dans sa minimap (bounding-box
    /// des fenêtres, une marge autour) : le tiling et les flottants sont
    /// montrés à leur place réelle.
    pub(super) fn overview_windows(&self, name: &str) -> Vec<(Rectangle, crate::hypr::WindowGeo)> {
        let wins: Vec<_> = self
            .ws_geos
            .iter()
            .filter(|w| w.workspace == name)
            .collect();
        if wins.is_empty() {
            return Vec::new();
        }
        let rects: Vec<_> = wins.iter().map(|w| w.rect).collect();
        let norm = normalize_rects(&rects);
        wins.into_iter()
            .zip(norm)
            .map(|(w, (x, y, wd, h))| {
                (
                    Rectangle::new(Point::new(x, y), Size::new(wd, h)),
                    w.clone(),
                )
            })
            .collect()
    }

    /// Intérieur d'une carte : la minimap sous le titre.
    fn overview_inner(rect: Rectangle) -> Rectangle {
        Rectangle::new(
            Point::new(rect.x + 12.0, rect.y + 40.0),
            Size::new(
                (rect.width - 24.0).max(10.0),
                (rect.height - 52.0).max(10.0),
            ),
        )
    }

    /// Rectangle à l'écran d'une fenêtre normalisée dans la minimap.
    fn overview_win_rect(inner: Rectangle, r: &Rectangle) -> Rectangle {
        Rectangle::new(
            Point::new(inner.x + r.x * inner.width, inner.y + r.y * inner.height),
            Size::new(r.width * inner.width, r.height * inner.height),
        )
    }

    /// Fenêtre sous le curseur dans la carte `card`, ou rien.
    fn overview_window_at(&self, card: usize, p: Point) -> Option<Win> {
        let rect = self
            .overview
            .as_ref()
            .map(|o| self.overview_surface(o))
            .unwrap_or_default();
        let (rect, c) = self.overview_layout(rect).get(card).cloned()?;
        let inner = Self::overview_inner(rect);
        if !inner.contains(p) {
            return None;
        }
        self.overview_windows(&c.name)
            .into_iter()
            .find_map(|(r, w)| {
                let wr = Self::overview_win_rect(inner, &r);
                wr.contains(p).then(|| Win {
                    address: w.address.clone(),
                    class: w.class.clone(),
                    title: w.title.clone(),
                })
            })
    }

    /// Ce que vise un clic droit en `at` dans la carte `card` (HIG MENU-06,
    /// ENT-07) : la fenêtre de la minimap sous le curseur ; sinon l'espace —
    /// fond de la minimap, titre, marge de la carte ; hors de la carte, rien.
    fn overview_aim(&self, card: usize, at: Point) -> Option<Aim> {
        if let Some(w) = self.overview_window_at(card, at) {
            return Some(Aim::Window(w));
        }
        let surface = self
            .overview
            .as_ref()
            .map(|o| self.overview_surface(o))
            .unwrap_or_default();
        self.overview_layout(surface)
            .get(card)
            .is_some_and(|(rect, _)| rect.contains(at))
            .then_some(Aim::Space)
    }

    pub(super) fn overview_update(&mut self, m: OMsg) -> Task<Msg> {
        match m {
            OMsg::Undo => {
                let Some(u) = self.overview.as_mut().and_then(|o| o.undo.take()) else {
                    return Task::none();
                };
                move_task(u.address, u.from)
            }
            OMsg::UndoClose => {
                if let Some(o) = self.overview.as_mut() {
                    o.undo = None;
                }
                Task::none()
            }
            OMsg::TipClose => {
                if let Some(o) = self.overview.as_mut() {
                    o.tip = None;
                }
                Task::none()
            }
            OMsg::Geos(list) => {
                self.ws_geos = list;
                Task::none()
            }
            OMsg::Grab(card, title) => {
                if self.overview.as_ref().is_some_and(|o| o.renaming.is_some()) {
                    return Task::none();
                }
                let Some(win) = self.overview.as_ref().map(|o| o.win) else {
                    return Task::none();
                };
                let start = self.cursor.get(&win).copied().unwrap_or_default();
                let window = if title {
                    None
                } else {
                    self.overview_window_at(card, start)
                };
                if let Some(o) = self.overview.as_mut() {
                    o.press = Some(Press {
                        card,
                        window,
                        start,
                        title,
                    });
                }
                Task::none()
            }
            OMsg::Context(card) | OMsg::CardContext(card) => {
                let Some(o) = self.overview.as_ref() else {
                    return Task::none();
                };
                if o.renaming.is_some() {
                    return Task::none();
                }
                let at = self.cursor.get(&o.win).copied().unwrap_or_default();
                let (surface, monitor) = (o.win, o.monitor.clone());
                match self.overview_aim(card, at) {
                    // La fenêtre a pu fermer depuis la dernière lecture des
                    // géométries : rien alors.
                    Some(Aim::Window(win)) => {
                        self.open_window_menu(surface, &monitor, &win.address)
                    }
                    Some(Aim::Space) => {
                        let name = self.overview_cards().get(card).map(|c| c.name.clone());
                        match name {
                            Some(name) => self.open_space_menu(surface, &monitor, card, &name),
                            None => Task::none(),
                        }
                    }
                    None => Task::none(),
                }
            }
            OMsg::Pick(name) => {
                let close = self.close_overview();
                Task::batch([focus_task(name), close])
            }
            OMsg::RenameStart(i) => {
                let Some(name) = self.overview_cards().get(i).map(|c| c.name.clone()) else {
                    return Task::none();
                };
                if let Some(o) = self.overview.as_mut() {
                    o.renaming = Some((i, name));
                }
                iced::widget::operation::focus(RENAME_ID)
            }
            OMsg::RenameFocus => iced::widget::operation::focus(RENAME_ID),
            OMsg::RenameDraft(s) => {
                if let Some((_, d)) = self.overview.as_mut().and_then(|o| o.renaming.as_mut()) {
                    *d = s;
                }
                Task::none()
            }
            OMsg::RenameSubmit => {
                // Un renommage déjà en vol : Entrée supplémentaire ignorée.
                if self.overview.as_ref().is_some_and(|o| o.renaming_pending) {
                    return Task::none();
                }
                let Some((i, name)) = self.overview.as_ref().and_then(|o| o.renaming.clone())
                else {
                    return Task::none();
                };
                let Some(card) = self.overview_cards().get(i).cloned() else {
                    return Task::none();
                };
                if name.trim().is_empty() || name == card.name {
                    return Task::none();
                }
                if let Some(o) = self.overview.as_mut() {
                    o.renaming_pending = true;
                }
                rename_task(card.id, name)
            }
            OMsg::RenameDone(r) => {
                let Some(o) = self.overview.as_mut() else {
                    return Task::none();
                };
                o.renaming_pending = false;
                match r {
                    // Confirmé : le champ se ferme, l'événement renameworkspace
                    // met le nom à jour partout.
                    Ok(()) => {
                        o.renaming = None;
                        Task::none()
                    }
                    // Échec (timeout du socket compris) : le champ reste ouvert,
                    // la bulle de notification porte l'erreur.
                    Err(e) => {
                        let msg = crate::tr!("Renommage de l'espace impossible : {e}", e = e);
                        crate::hypr::notify(0, 8000, &msg);
                        Task::none()
                    }
                }
            }
            // Un écran qui compte ses workspaces en a un de plus.
            OMsg::NewWorkspace if self.overview_space().is_some() => {
                match self
                    .overview_space()
                    .filter(|(_, n)| *n < crate::univers::MAX)
                {
                    Some((screen, n)) => self.set_space(
                        screen,
                        crate::univers::Space {
                            shape: None,
                            count: Some(n + 1),
                        },
                    ),
                    None => Task::none(),
                }
            }
            OMsg::NewWorkspace => match next_workspace(&self.workspaces) {
                Some(next) => focus_task(next.to_string()),
                // Le bouton est alors désactivé (HIG PAT-10).
                None => Task::none(),
            },
        }
    }

    /// Relâché dans l'écran : clic (ouvrir), dépôt (changer d'espace), ou
    /// double-clic sur un titre (renommer).
    pub(super) fn overview_release(&mut self) -> Task<Msg> {
        let Some(o) = self.overview.as_ref() else {
            return Task::none();
        };
        let win = o.win;
        let press = o.press.clone();
        let last_title = o.last_title;
        let Some(p) = press else {
            return Task::none();
        };
        let cur = self.cursor.get(&win).copied().unwrap_or(p.start);
        if p.title {
            // Double-clic sur le titre : renommer.
            let now = Instant::now();
            let double = last_title
                .is_some_and(|(i, at)| i == p.card && now.duration_since(at) < super::DOUBLE_CLICK);
            if let Some(o) = self.overview.as_mut() {
                o.press = None;
                o.last_title = if double { None } else { Some((p.card, now)) };
            }
            if double {
                return self.overview_update(OMsg::RenameStart(p.card));
            }
            return Task::none();
        }
        if let Some(o) = self.overview.as_mut() {
            o.press = None;
        }
        let moved = cur.distance(p.start) > super::DRAG_THRESHOLD;
        if !moved {
            return match &p.window {
                // Clic sur une fenêtre : au premier plan, et on referme.
                Some(w) => {
                    let close = self.close_overview();
                    Task::batch([focus_window_task(w.address.clone()), close])
                }
                // Clic sur le fond d'une carte : afficher ce workspace.
                None => {
                    let name = self
                        .overview_cards()
                        .get(p.card)
                        .map(|c| c.name.clone())
                        .unwrap_or_default();
                    if name.is_empty() {
                        Task::none()
                    } else {
                        self.overview_update(OMsg::Pick(name))
                    }
                }
            };
        }
        let Some(w) = &p.window else {
            return Task::none();
        };
        // Déposé sur une carte : la fenêtre change d'espace (sans y aller).
        let surface = self
            .overview
            .as_ref()
            .map(|o| self.overview_surface(o))
            .unwrap_or_default();
        let target = self
            .overview_layout(surface)
            .into_iter()
            .find(|(r, _)| r.contains(cur))
            .map(|(_, c)| c);
        let Some(card) = target else {
            return Task::none();
        };
        let same = self
            .ws_geos
            .iter()
            .any(|g| g.address == w.address && g.workspace == card.name);
        if same {
            return Task::none();
        }
        // Le glisser a servi : son astuce ne revient plus (HIG DAT-07).
        if let Some(o) = self.overview.as_mut()
            && o.tip.is_some_and(|t| t.id == "apercu-glisser")
        {
            o.tip = None;
        }
        // Le déplacement se propose à l'annulation (HIG DAT-12).
        let from = self
            .ws_geos
            .iter()
            .find(|g| g.address == w.address)
            .map(|g| g.workspace.clone());
        if let Some(o) = self.overview.as_mut() {
            o.undo = from.map(|from| MoveUndo {
                address: w.address.clone(),
                name: if w.title.trim().is_empty() {
                    w.class.clone()
                } else {
                    w.title.clone()
                },
                from,
                to: card.name.clone(),
            });
        }
        let used = self.tip_used("apercu-glisser");
        Task::batch([used, move_task(w.address.clone(), card.name.clone())])
    }

    /// Clavier de l'écran : Échap referme (annule d'abord le renommage),
    /// Entrée ouvre l'espace choisi, les flèches déplacent le choix ; Tab
    /// descend, Maj+Tab remonte comme la flèche haut (HIG ENT-05).
    pub(super) fn overview_key(&mut self, key: &keyboard::Key, shift: bool) -> Task<Msg> {
        use keyboard::key::Named;
        // Renommage : Échap annule, la saisie garde le reste (Entrée soumet).
        if self.overview.as_ref().is_some_and(|o| o.renaming.is_some()) {
            if matches!(key, keyboard::Key::Named(Named::Escape))
                && let Some(o) = self.overview.as_mut()
            {
                o.renaming = None;
            }
            return Task::none();
        }
        // Fenêtre saisie : Échap interrompt le glisser, l'écran reste
        // ouvert (HIG DAT-12) ; le relâché ne dépose plus rien.
        if matches!(key, keyboard::Key::Named(Named::Escape))
            && let Some(o) = self.overview.as_mut()
            && o.press
                .as_ref()
                .is_some_and(|p| !p.title && p.window.is_some())
        {
            o.press = None;
            return Task::none();
        }
        let selected = match self.overview.as_ref() {
            Some(o) => o.selected,
            None => return Task::none(),
        };
        let cards = self.overview_cards();
        let n = cards.len();
        if n == 0 {
            return Task::none();
        }
        match key {
            keyboard::Key::Named(Named::Escape) => self.close_overview(),
            keyboard::Key::Named(Named::Enter) => {
                let Some(card) = cards.get(selected) else {
                    return Task::none();
                };
                self.overview_update(OMsg::Pick(card.name.clone()))
            }
            keyboard::Key::Named(Named::Tab) => {
                self.overview_select(row_step(selected, n, !shift));
                Task::none()
            }
            keyboard::Key::Named(Named::ArrowDown) => {
                self.overview_select(row_step(selected, n, true));
                Task::none()
            }
            keyboard::Key::Named(Named::ArrowUp) => {
                self.overview_select(row_step(selected, n, false));
                Task::none()
            }
            keyboard::Key::Named(Named::ArrowLeft) => {
                self.overview_select(selected.saturating_sub(1));
                Task::none()
            }
            keyboard::Key::Named(Named::ArrowRight) => {
                self.overview_select((selected + 1).min(n - 1));
                Task::none()
            }
            _ => Task::none(),
        }
    }

    fn overview_select(&mut self, i: usize) {
        if let Some(o) = self.overview.as_mut() {
            o.selected = i;
        }
    }

    /// Les cartes ont changé (`before` : celles d'avant) : la sélection suit
    /// sa carte ; partie, elle va à la voisine la plus proche (HIG ENT-14).
    pub(super) fn overview_follow(&mut self, before: &[WsCard]) {
        let after = self.overview_cards();
        if let Some(o) = self.overview.as_mut() {
            o.selected = follow(before, &after, o.selected);
        }
    }
}

/// Rang de la carte choisie après un changement des cartes : la même
/// (par son identifiant, un renommage ne la perd pas) ; disparue, la
/// suivante qui reste, sinon la précédente (HIG ENT-14).
fn follow(before: &[WsCard], after: &[WsCard], selected: usize) -> usize {
    let at = |c: &WsCard| after.iter().position(|a| a.id == c.id);
    if let Some(i) = before.get(selected).and_then(at) {
        return i;
    }
    let next = before.iter().skip(selected + 1).find_map(at);
    let prev = || before.iter().take(selected).rev().find_map(at);
    next.or_else(prev)
        .unwrap_or_else(|| selected.min(after.len().saturating_sub(1)))
}

/// Carte d'un rang en dessous (ou au-dessus) parmi `n` cartes en grille
/// presque carrée : même colonne ; aux extrémités, on reste.
fn row_step(selected: usize, n: usize, down: bool) -> usize {
    let cols = (n as f32).sqrt().ceil() as usize;
    if down {
        (selected + cols).min(n - 1)
    } else {
        selected.saturating_sub(cols.max(1))
    }
}

/// Carte qui reçoit la fenêtre glissée : sous le curseur, et autre que celle
/// d'où elle vient — y déposer ne fait rien, elle ne se montre donc pas comme
/// une cible (HIG DAT-08).
fn is_drop_target(dragging: Option<&Press>, card: usize, under: bool) -> bool {
    under && dragging.is_some_and(|p| p.card != card)
}

/// Va au workspace (hors du fil de l'interface).
pub(super) fn focus_task(name: String) -> Task<Msg> {
    Task::perform(
        async move {
            let _ = tokio::task::spawn_blocking(move || crate::hypr::focus_workspace(&name)).await;
        },
        |_| Msg::Noop,
    )
}

/// Met une fenêtre au premier plan.
pub(super) fn focus_window_task(address: String) -> Task<Msg> {
    Task::perform(
        async move {
            let _ = tokio::task::spawn_blocking(move || crate::hypr::focus_window(&address)).await;
        },
        |_| Msg::Noop,
    )
}

/// Change une fenêtre d'espace sans la suivre.
pub(super) fn move_task(address: String, workspace: String) -> Task<Msg> {
    Task::perform(
        async move {
            let _ =
                tokio::task::spawn_blocking(move || crate::hypr::move_window(&address, &workspace))
                    .await;
        },
        |_| Msg::Noop,
    )
}

/// Renomme un espace pour la session ; le résultat revient à l'écran
/// (échec silencieux interdit : timeout du socket compris).
fn rename_task(id: i64, name: String) -> Task<Msg> {
    Task::perform(
        async move {
            match tokio::task::spawn_blocking(move || crate::hypr::rename_workspace(id, &name))
                .await
            {
                Ok(Ok(())) => Ok(()),
                Ok(Err(e)) => Err(e.to_string()),
                Err(e) => Err(e.to_string()),
            }
        },
        |r| Msg::Overview(OMsg::RenameDone(r)),
    )
}

impl App {
    pub(super) fn view_overview(&self) -> Element<'_, Msg> {
        let Some(o) = &self.overview else {
            return Space::new().into();
        };
        let th = &self.cfg.general.theme;
        let alpha = o.visibility.value(Instant::now());
        let fg = color(th.fg, alpha);
        // Texte secondaire : celle du thème (4,5:1 sur son fond), à l'alpha du
        // fondu (HIG LAY-08).
        let dim = color(crate::theme::readable(th.fg, th.bg, th.accent).dim, alpha);
        let accent = color(th.accent, alpha);
        // Encre lisible sur l'accent, à l'alpha du fondu.
        let on_accent = {
            let c = super::design::on_accent(
                color(th.accent, 1.0),
                color(th.fg, 1.0),
                color(th.bg, 1.0),
            );
            Color {
                a: c.a * alpha,
                ..c
            }
        };
        let bg = color(th.bg, 0.66 * alpha);
        let surface = self.overview_surface(o);
        let cards = self.overview_layout(surface);
        let dragging = o
            .press
            .as_ref()
            .filter(|p| !p.title && p.window.is_some())
            .filter(|p| {
                self.cursor
                    .get(&o.win)
                    .copied()
                    .unwrap_or(p.start)
                    .distance(p.start)
                    > DRAG_IMAGE_THRESHOLD
            })
            .cloned();

        // Titre.
        let title = container(
            text(crate::i18n::tr("Espaces de travail"))
                .font(self.font)
                .size(crate::ui::tokens::ts(22.0))
                .color(fg),
        )
        .height(TITLE_H)
        .center_y(TITLE_H)
        .center_x(Length::Fill);

        // Aides et « + Nouvel espace ».
        let hint = |keys: &'static str, label: &'static str| {
            container(
                row![
                    container(
                        text(keys)
                            .font(self.font)
                            .size(crate::ui::tokens::ts(12.0))
                            .color(fg)
                    )
                    .padding([3, 8])
                    .style(move |_| container::Style {
                        border: Border::default().rounded(6).width(1).color(Color {
                            a: 0.35 * alpha,
                            ..fg
                        }),
                        ..Default::default()
                    }),
                    text(crate::i18n::tr(label))
                        .font(self.font)
                        .size(crate::ui::tokens::ts(12.0))
                        .color(dim),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
            )
        };
        let accent_soft = color(th.accent, alpha * 0.88);
        // À la limite, le bouton se désactive et dit pourquoi (HIG PAT-10).
        let can_add = match self.overview_space() {
            Some((_, n)) => n < crate::univers::MAX,
            None => next_workspace(&self.workspaces).is_some(),
        };
        let (add_fg, add_off) = if can_add {
            (on_accent, None)
        } else {
            (
                dim,
                Some(Color {
                    a: 0.12 * alpha,
                    ..fg
                }),
            )
        };
        let add = button(
            row![
                text("+")
                    .font(self.font)
                    .size(crate::ui::tokens::ts(15.0))
                    .color(add_fg),
                text(crate::i18n::tr("Nouvel espace"))
                    .font(self.font)
                    .size(crate::ui::tokens::ts(13.0))
                    .color(add_fg),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
        )
        .padding([6, 14])
        .on_press_maybe(can_add.then_some(Msg::Overview(OMsg::NewWorkspace)))
        .style(move |_, st| button::Style {
            background: Some(
                match (add_off, st) {
                    (Some(off), _) => off,
                    (None, button::Status::Hovered) => accent,
                    (None, _) => accent_soft,
                }
                .into(),
            ),
            border: Border::default().rounded(super::design::SMALL_RADIUS),
            text_color: add_fg,
            ..Default::default()
        });
        let tip_bg = color(th.bg, 1.0);
        let add: Element<'_, Msg> = if can_add {
            add.into()
        } else {
            iced::widget::tooltip(
                add,
                text(crate::tr!(
                    "{n} espaces au plus : fermez-en un pour en créer un autre",
                    n = MAX_WORKSPACES
                ))
                .font(self.font)
                .size(crate::ui::tokens::ts_tooltip(11.0))
                .color(fg),
                iced::widget::tooltip::Position::Top,
            )
            .style(move |_| container::Style {
                text_color: Some(fg),
                background: Some(tip_bg.into()),
                border: Border::default().rounded(super::design::SMALL_RADIUS),
                ..Default::default()
            })
            .into()
        };
        let hints = row![
            hint("↑↓←→", "Naviguer"),
            hint("Entrée", "Ouvrir"),
            hint(
                "Échap",
                if dragging.is_some() {
                    "Annuler le glisser"
                } else {
                    "Fermer"
                },
            ),
            Space::new().width(Length::Fill),
            add,
        ]
        .spacing(18)
        .align_y(Alignment::Center)
        .padding([0.0, MARGIN])
        .height(HINTS_H);

        let (inset_top, inset_bottom) = self.overview_insets();
        // Astuce de cette ouverture (HIG DAT-07), au-dessus de l'aide ; un
        // clic dessus ne passe pas au fond.
        let tip: Element<'_, Msg> = match (&o.undo, o.tip) {
            // Déplacement déposé : « Annuler » prend la place de l'astuce.
            (Some(u), _) => container(
                iced::widget::mouse_area(super::search::notice_row(
                    self,
                    "edit-undo",
                    crate::tr!(
                        "« {name} » déplacée vers l'espace {to}",
                        name = crate::ui::plugins::bar::surface::truncate(&u.name, 40),
                        to = u.to
                    ),
                    Some((
                        crate::i18n::tr("Annuler le déplacement").to_string(),
                        Msg::Overview(OMsg::Undo),
                    )),
                    fg,
                    dim,
                    Msg::Overview(OMsg::UndoClose),
                    "Fermer",
                ))
                .on_press(Msg::Noop),
            )
            .max_width(560)
            .height(TIP_H)
            .center_y(TIP_H)
            .into(),
            (None, Some(t)) => container(
                iced::widget::mouse_area(super::search::tip_row(
                    self,
                    t,
                    fg,
                    dim,
                    Msg::Overview(OMsg::TipClose),
                ))
                .on_press(Msg::Noop),
            )
            .max_width(560)
            .height(TIP_H)
            .center_y(TIP_H)
            .into(),
            (None, None) => Space::new().into(),
        };
        let tip = container(tip).center_x(Length::Fill);
        let content = column![title, Space::new().height(Length::Fill), tip, hints]
            .width(Length::Fill)
            .height(Length::Fill)
            .padding(iced::Padding {
                top: inset_top,
                bottom: inset_bottom,
                ..iced::Padding::ZERO
            });

        // Fond assombri, les cartes posées aux rectangles du layout partagé
        // (le dépôt d'une fenêtre relit exactement ces rectangles), la
        // fenêtre glissée tout au-dessus.
        let mut layers = stack![container(content).style(move |_| container::Style {
            background: Some(bg.into()),
            ..Default::default()
        })];
        for (i, (rect, card)) in cards.iter().enumerate() {
            let card = self.overview_card(alpha, rect, card, i, o, &dragging, on_accent);
            layers = layers.push(
                container(container(card).width(rect.width).height(rect.height))
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .padding(iced::Padding {
                        top: rect.y.max(0.0),
                        left: rect.x.max(0.0),
                        right: (surface.width - rect.x - rect.width).max(0.0),
                        bottom: (surface.height - rect.y - rect.height).max(0.0),
                    }),
            );
        }
        if let Some(p) = &dragging
            && let Some(pos) = self.cursor.get(&o.win)
        {
            let win = p.window.as_ref();
            let img = win
                .and_then(|w| self.class_imgs.get(&w.class))
                .copied()
                .unwrap_or(IconImg::None);
            let label = win.map(|w| truncate(&w.title, 26)).unwrap_or_default();
            let th_bg = th.bg;
            let chip = container(
                row![
                    self.img_element(img, 18.0, alpha)
                        .unwrap_or_else(|| Space::new().width(18).height(18).into()),
                    text(label)
                        .font(self.font)
                        .size(crate::ui::tokens::ts(12.0))
                        .color(fg),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
            )
            .padding([8, 12])
            .style(move |_| container::Style {
                background: Some(color(th_bg, DRAG_IMAGE_OPACITY * alpha).into()),
                border: Border::default()
                    .rounded(super::design::SMALL_RADIUS)
                    .width(1)
                    .color(accent),
                shadow: Shadow {
                    color: Color::from_rgba(0.0, 0.0, 0.0, 0.4 * alpha),
                    offset: Vector::new(0.0, 6.0),
                    blur_radius: 16.0,
                },
                ..Default::default()
            });
            layers = layers.push(
                container(container(chip))
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .padding(iced::Padding {
                        top: (pos.y + 14.0).max(0.0),
                        left: (pos.x + 14.0).max(0.0),
                        right: 0.0,
                        bottom: 0.0,
                    }),
            );
            // Main fermée pendant tout le glisser (HIG DAT-17) : une couche
            // au-dessus de tout, sans gestionnaire, qui ne prend que le
            // curseur (le relâchement est global, `Msg::Released`).
            layers = layers.push(
                mouse_area(Space::new().width(Length::Fill).height(Length::Fill))
                    .interaction(iced::mouse::Interaction::Grabbing),
            );
        }
        layers.into()
    }

    /// Une carte : titre (double-clic : renommer), badge « Actif », minimap.
    #[allow(clippy::too_many_arguments)]
    fn overview_card(
        &self,
        alpha: f32,
        rect: &Rectangle,
        card: &WsCard,
        index: usize,
        o: &Overview,
        dragging: &Option<Press>,
        on_accent: Color,
    ) -> Element<'_, Msg> {
        let th = &self.cfg.general.theme;
        let fg = color(th.fg, alpha);
        // Texte secondaire : celle du thème, sur le fond des cartes (HIG LAY-08).
        let dim = color(crate::theme::readable(th.fg, th.bg, th.accent).dim, alpha);
        let accent = color(th.accent, alpha);
        let card_bg = color(th.bg, 0.94 * alpha);
        let i = index;
        let selected = o.selected == i;
        // Cible du dépôt : la carte sous le curseur pendant un glisser, sauf
        // celle d'origine de la fenêtre glissée (HIG DAT-08).
        let drop_target = is_drop_target(
            dragging.as_ref(),
            i,
            self.cursor
                .get(&o.win)
                .copied()
                .is_some_and(|p| rect.contains(p)),
        );
        let active = card.active;

        // Titre : renommage en cours, ou « Nom » (+ écran si plusieurs).
        let multi = self.monitors.len() > 1;
        let header: Element<'_, Msg> = if o.renaming.as_ref().is_some_and(|(ri, _)| *ri == i) {
            let draft = o
                .renaming
                .as_ref()
                .map(|(_, d)| d.clone())
                .unwrap_or_default();
            // En vol : le champ reste ouvert et s'atténue, la réponse
            // (confirmée ou en erreur) le referme ou l'éclaire.
            let t = if o.renaming_pending {
                alpha * 0.6
            } else {
                alpha
            };
            iced::widget::sensor(
                text_input(crate::i18n::tr("Nom de l'espace"), &draft)
                    .id(RENAME_ID)
                    .on_input(|s| Msg::Overview(OMsg::RenameDraft(s)))
                    .on_submit(Msg::Overview(OMsg::RenameSubmit))
                    .font(self.font)
                    .size(crate::ui::tokens::ts(13.0))
                    .padding(4)
                    .width(Length::Fill)
                    .style(move |theme, status| {
                        let mut s = iced::widget::text_input::default(theme, status);
                        s.background = Background::Color(Color { a: 0.08 * t, ..fg });
                        s.border = Border::default().rounded(6).width(1).color(accent);
                        s
                    }),
            )
            .on_show(|_| Msg::Overview(OMsg::RenameFocus))
            .into()
        } else {
            mouse_area(
                row![
                    text(card.label.clone())
                        .font(self.font)
                        .size(crate::ui::tokens::ts(15.0))
                        .color(if active { accent } else { fg }),
                    (multi && !card.monitor.is_empty()).then(|| {
                        text(card.monitor.clone())
                            .font(self.font)
                            .size(crate::ui::tokens::ts(11.0))
                            .color(dim)
                    }),
                    Space::new().width(Length::Fill),
                    (active).then(|| {
                        container(
                            text(crate::i18n::tr("Actif"))
                                .font(self.font)
                                .size(crate::ui::tokens::ts(11.0))
                                .color(on_accent),
                        )
                        .padding([3, 10])
                        .style(move |_| container::Style {
                            background: Some(accent.into()),
                            border: Border::default().rounded(10),
                            ..Default::default()
                        })
                    }),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
            )
            .on_press(Msg::Overview(OMsg::Grab(i, true)))
            // Clic droit sur le titre : menu de l'espace (HIG ENT-07).
            .on_right_press(Msg::Overview(OMsg::CardContext(i)))
            .into()
        };

        // Minimap : les fenêtres à leur place, saisissables.
        let inner = Self::overview_inner(*rect);
        let wins = self.overview_windows(&card.name);
        let mut minimap = stack![];
        if wins.is_empty() {
            minimap = minimap.push(
                container(
                    text(crate::i18n::tr("Aucune fenêtre"))
                        .font(self.font)
                        .size(crate::ui::tokens::ts(12.0))
                        .color(dim),
                )
                .width(Length::Fill)
                .height(Length::Fill)
                .center_x(Length::Fill)
                .center_y(Length::Fill),
            );
        }
        for (r, w) in &wins {
            let wr = Self::overview_win_rect(inner, r);
            let img = self
                .class_imgs
                .get(&w.class)
                .copied()
                .unwrap_or(IconImg::None);
            let left = (wr.x - inner.x).max(0.0);
            let top = (wr.y - inner.y).max(0.0);
            let right = (inner.width - left - wr.width).max(0.0);
            let bottom = (inner.height - top - wr.height).max(0.0);
            let win_card = container(
                row![
                    self.img_element(img, 13.0, alpha)
                        .unwrap_or_else(|| Space::new().width(13).height(13).into()),
                    text(truncate(&w.title, 22))
                        .font(self.font)
                        .size(crate::ui::tokens::ts(10.0))
                        .color(fg),
                ]
                .spacing(4)
                .align_y(Alignment::Center),
            )
            .padding([4, 6])
            .width(wr.width.max(22.0))
            .height(wr.height.max(16.0))
            .style(move |_| container::Style {
                background: Some(
                    Color {
                        a: 0.13 * alpha,
                        ..fg
                    }
                    .into(),
                ),
                border: Border::default().rounded(5).width(1).color(Color {
                    a: 0.22 * alpha,
                    ..fg
                }),
                ..Default::default()
            });
            minimap = minimap.push(
                container(win_card)
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .padding(iced::Padding {
                        top,
                        right,
                        bottom,
                        left,
                    }),
            );
        }
        // Saisie dans la minimap : fenêtre (glisser) ou fond (ouvrir l'espace) ;
        // clic droit sur une fenêtre : son menu (HIG MENU-06).
        let minimap = mouse_area(container(minimap).width(Length::Fill).height(Length::Fill))
            .on_press(Msg::Overview(OMsg::Grab(i, false)))
            .on_right_press(Msg::Overview(OMsg::Context(i)));

        let border = if drop_target {
            Border::default()
                .rounded(super::design::RADIUS)
                .width(2)
                .color(accent)
        } else if active || selected {
            Border::default()
                .rounded(super::design::RADIUS)
                .width(1.5)
                .color(accent)
        } else {
            Border::default()
                .rounded(super::design::RADIUS)
                .width(1)
                .color(Color {
                    a: 0.14 * alpha,
                    ..fg
                })
        };
        let card = container(
            column![
                container(header)
                    .height(40.0)
                    .center_y(40.0)
                    .padding([0, 12]),
                container(minimap)
                    .padding(iced::Padding {
                        top: 0.0,
                        right: 12.0,
                        bottom: 12.0,
                        left: 12.0,
                    })
                    .width(Length::Fill)
                    .height(Length::Fill),
            ]
            .width(Length::Fill)
            .height(Length::Fill),
        )
        .width(rect.width)
        .height(rect.height)
        .style(move |_| container::Style {
            background: Some(card_bg.into()),
            border,
            shadow: if drop_target {
                Shadow {
                    color: Color::from_rgba(0.0, 0.0, 0.0, 0.35 * alpha),
                    offset: Vector::new(0.0, 6.0),
                    blur_radius: 18.0,
                }
            } else {
                Shadow::default()
            },
            text_color: Some(fg),
            ..Default::default()
        });
        // Clic droit sur la marge de la carte : menu de l'espace (HIG ENT-07) ;
        // le titre et la minimap gardent leur propre clic droit.
        mouse_area(card)
            .on_right_press(Msg::Overview(OMsg::CardContext(i)))
            .into()
    }
}

/// Titre court : une fenêtre de minimap n'a pas la place d'un long titre.
fn truncate(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_string();
    }
    let cut: String = s.chars().take(max.saturating_sub(1)).collect();
    format!("{cut}…")
}

/// Normalise des rectangles globaux en 0..1 : bounding-box du contenu avec
/// une marge de 4 % autour (les fenêtres plein écran y tiennent), une place
/// minimale gardée pour les fenêtres minuscules.
fn normalize_rects(rects: &[(i32, i32, i32, i32)]) -> Vec<(f32, f32, f32, f32)> {
    if rects.is_empty() {
        return Vec::new();
    }
    let (mut x0, mut y0, mut x1, mut y1) = (i32::MAX, i32::MAX, i32::MIN, i32::MIN);
    for &(x, y, w, h) in rects {
        x0 = x0.min(x);
        y0 = y0.min(y);
        x1 = x1.max(x + w);
        y1 = y1.max(y + h);
    }
    let pad_w = (((x1 - x0) as f32 * 0.04).max(8.0)) as i32;
    let pad_h = (((y1 - y0) as f32 * 0.04).max(8.0)) as i32;
    let (bx, by, bw, bh) = (
        x0 - pad_w,
        y0 - pad_h,
        x1 - x0 + 2 * pad_w,
        y1 - y0 + 2 * pad_h,
    );
    rects
        .iter()
        .map(|&(x, y, w, h)| {
            let nx = |v: i32| ((v - bx) as f32 / bw.max(1) as f32).clamp(0.0, 1.0);
            let ny = |v: i32| ((v - by) as f32 / bh.max(1) as f32).clamp(0.0, 1.0);
            (
                nx(x),
                ny(y),
                (nx(x + w) - nx(x)).max(0.05),
                (ny(y + h) - ny(y)).max(0.05),
            )
        })
        .collect()
}

/// Numéro du prochain espace, ou `None` à la limite (`MAX_WORKSPACES`).
fn next_workspace(workspaces: &[crate::hypr::Workspace]) -> Option<i64> {
    let next = workspaces.iter().map(|w| w.id).max().unwrap_or(0).max(0) + 1;
    (next <= i64::from(MAX_WORKSPACES)).then_some(next)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::WsSelector;

    /// « + Nouvel espace » s'arrête à la limite au lieu d'échouer en
    /// silence (HIG PAT-10).
    #[test]
    fn nouvel_espace_jusqu_a_la_limite() {
        let ws = |id: i64| crate::hypr::Workspace {
            id,
            name: id.to_string(),
            monitor: String::new(),
            windows: 0,
            fullscreen: false,
            layout: String::new(),
            local: None,
        };
        assert_eq!(next_workspace(&[]), Some(1));
        assert_eq!(next_workspace(&[ws(-98), ws(2)]), Some(3));
        let max = i64::from(MAX_WORKSPACES);
        assert_eq!(next_workspace(&[ws(max - 1)]), Some(max));
        assert_eq!(next_workspace(&[ws(max)]), None);
    }

    #[test]
    fn minimap_normalise_le_contenu() {
        // Deux fenêtres en mosaïque : côte à côte, toute la hauteur.
        let r = normalize_rects(&[(0, 44, 720, 856), (720, 44, 720, 856)]);
        assert_eq!(r.len(), 2);
        assert!((r[0].0 - r[1].0).abs() > 0.3, "côte à côte");
        assert!(r[0].3 > 0.9 && r[1].3 > 0.9, "toute la hauteur");
        // La bounding-box : contenu aux bornes 0..1, marge autour.
        let r = normalize_rects(&[(100, 100, 200, 100)]);
        assert_eq!(r.len(), 1);
        assert!(r[0].0 > 0.0 && r[0].1 > 0.0, "marge");
        assert!((r[0].0 + r[0].2) < 1.0 && (r[0].1 + r[0].3) < 1.0, "marge");
        assert!(normalize_rects(&[]).is_empty());
    }

    #[test]
    fn le_selecteur_va_et_vient() {
        for (s, v) in [
            ("relief", WsSelector::Relief),
            ("rail", WsSelector::Rail),
            ("thumbnails", WsSelector::Miniatures),
            ("icons", WsSelector::Icones),
        ] {
            assert_eq!(WsSelector::parse(s), Some(v));
            assert_eq!(v.as_str(), s);
        }
        assert_eq!(WsSelector::parse("inconnu"), None);
    }

    /// Cinq espaces en grille de trois colonnes : Tab descend d'un rang,
    /// Maj+Tab remonte comme la flèche haut (HIG ENT-05) ; aux bords, on reste.
    #[test]
    fn tab_et_maj_tab_changent_de_rang() {
        assert_eq!(row_step(0, 5, true), 3);
        assert_eq!(row_step(1, 5, true), 4);
        assert_eq!(row_step(4, 5, true), 4);
        assert_eq!(row_step(4, 5, false), 1);
        assert_eq!(row_step(0, 5, false), 0);
        assert_eq!(row_step(0, 1, false), 0);
    }

    /// Seule une carte autre que celle d'origine se montre comme cible du
    /// dépôt, et seulement sous le curseur (HIG DAT-08).
    #[test]
    fn la_carte_d_origine_n_est_pas_une_cible() {
        let presse = |card| {
            Some(Press {
                card,
                window: None,
                start: Point::ORIGIN,
                title: false,
            })
        };
        let glisse = presse(1);
        let glisse = glisse.as_ref();
        assert!(!is_drop_target(None, 2, true), "sans glisser");
        assert!(is_drop_target(glisse, 2, true));
        assert!(
            !is_drop_target(glisse, 1, true),
            "la carte d'où vient la fenêtre"
        );
        assert!(!is_drop_target(glisse, 2, false), "hors du curseur");
    }

    /// Clic droit dans une carte (HIG MENU-06, ENT-07) : sur une fenêtre de
    /// la minimap, son menu ; sur le fond de la minimap, le titre ou la marge
    /// de la carte, celui de l'espace ; hors de la carte, rien.
    #[test]
    fn le_clic_droit_vise_la_fenetre_ou_l_espace() {
        let mut app = App::boot_with(
            std::path::PathBuf::from("/tmp/hyprdesk-apercu-tests/config.lua"),
            true,
        )
        .0;
        app.monitors = vec![crate::hypr::Monitor {
            dpms_off: false,
            name: "A".into(),
            width: 1440,
            height: 900,
            workspace: "Projet 1".into(),
            base: String::new(),
            focused: true,
            scale: 1.0,
            reserved: (0.0, 0.0, 0.0, 0.0),
            universe: None,
            x: 0.0,
            y: 0.0,
        }];
        let win = Id::unique();
        app.overview = Some(Overview::new(
            win,
            "A".into(),
            Fade {
                from: 1.0,
                to: 1.0,
                start: Instant::now(),
                dur: std::time::Duration::ZERO,
            },
        ));
        app.workspaces = (1..=2)
            .map(|id| crate::hypr::Workspace {
                id,
                name: format!("Projet {id}"),
                monitor: "A".into(),
                windows: 1,
                fullscreen: false,
                layout: String::new(),
                local: None,
            })
            .collect();
        // Une seule fenêtre dans l'espace 1 : sa miniature couvre le centre
        // de la minimap.
        app.ws_geos = vec![crate::hypr::WindowGeo {
            address: "0x6".into(),
            class: "kitty".into(),
            title: "zsh".into(),
            workspace: "Projet 1".into(),
            floating: false,
            rect: (0, 0, 800, 600),
            fullscreen: false,
        }];
        let cards = app.overview_layout(Size::new(1440.0, 900.0));
        let (r0, _) = cards[0];
        let (r1, _) = cards[1];
        assert!(
            matches!(app.overview_aim(0, r0.center()), Some(Aim::Window(_))),
            "la fenêtre sous le curseur"
        );
        assert_eq!(
            app.overview_aim(0, Point::new(r0.x + 20.0, r0.y + 20.0)),
            Some(Aim::Space),
            "le titre"
        );
        assert_eq!(
            app.overview_aim(0, Point::new(r0.x + 4.0, r0.y + r0.height - 4.0)),
            Some(Aim::Space),
            "la marge de la carte"
        );
        assert_eq!(app.overview_aim(1, r1.center()), Some(Aim::Space));
        assert_eq!(app.overview_aim(0, r1.center()), None, "hors de sa carte");
        assert_eq!(app.overview_aim(7, r0.center()), None, "carte inconnue");
    }

    /// La pastille paraît avant que le geste cesse d'être un clic (HIG
    /// DAT-19), et elle laisse voir ce qu'elle survole (HIG DAT-16).
    #[test]
    fn la_pastille_precede_le_clic_et_reste_translucide() {
        const { assert!(DRAG_IMAGE_THRESHOLD < super::super::DRAG_THRESHOLD) };
        const { assert!(DRAG_IMAGE_OPACITY > 0.5 && DRAG_IMAGE_OPACITY < 0.9) };
    }

    /// L'astuce de l'aperçu (HIG DAT-07) a sa place : les cartes remontent
    /// tant qu'elle est là et retrouvent la leur quand elle est fermée.
    #[test]
    fn l_astuce_a_sa_place() {
        let mut app = App::boot_with(
            std::path::PathBuf::from("/tmp/hyprdesk-apercu-tests/config.lua"),
            true,
        )
        .0;
        app.monitors = vec![crate::hypr::Monitor {
            dpms_off: false,
            name: "A".into(),
            width: 1440,
            height: 900,
            workspace: "Projet 1".into(),
            base: String::new(),
            focused: true,
            scale: 1.0,
            reserved: (0.0, 0.0, 0.0, 0.0),
            universe: None,
            x: 0.0,
            y: 0.0,
        }];
        app.overview = Some(Overview::new(
            Id::unique(),
            "A".into(),
            Fade {
                from: 1.0,
                to: 1.0,
                start: Instant::now(),
                dur: std::time::Duration::ZERO,
            },
        ));
        app.workspaces = (1..=4)
            .map(|id| crate::hypr::Workspace {
                id,
                name: format!("Projet {id}"),
                monitor: "A".into(),
                windows: 1,
                fullscreen: false,
                layout: String::new(),
                local: None,
            })
            .collect();
        let bas = |app: &App| {
            app.overview_layout(Size::new(1440.0, 900.0))
                .iter()
                .map(|(r, _)| r.y + r.height)
                .fold(0.0_f32, f32::max)
        };
        let libre = bas(&app);
        let tip = crate::tips::TIPS
            .iter()
            .find(|t| t.id == "apercu-glisser")
            .unwrap();
        app.overview.as_mut().unwrap().tip = Some(tip);
        assert!(bas(&app) < libre - 1.0, "les cartes laissent la place");
        let _ = app.overview_update(OMsg::TipClose);
        assert!(app.overview.as_ref().unwrap().tip.is_none());
        assert!((bas(&app) - libre).abs() < 0.01);
    }

    /// La carte choisie disparaît : la sélection va à la voisine qui reste ;
    /// une carte disparue avant elle ne la déplace pas (HIG ENT-14).
    #[test]
    fn la_selection_suit_sa_carte() {
        let cards = |ids: &[i64]| -> Vec<WsCard> {
            ids.iter()
                .map(|&id| WsCard {
                    name: id.to_string(),
                    label: String::new(),
                    monitor: "A".into(),
                    active: false,
                    id,
                })
                .collect()
        };
        let avant = cards(&[1, 2, 3]);
        // La carte 2 part : la 3, qui la suivait, est choisie.
        assert_eq!(follow(&avant, &cards(&[1, 3]), 1), 1);
        // La dernière part : la précédente.
        assert_eq!(follow(&avant, &cards(&[1, 2]), 2), 1);
        // La 1 part, la 3 était choisie : elle le reste, à son nouveau rang.
        assert_eq!(follow(&avant, &cards(&[2, 3]), 2), 1);
        // Une carte arrive devant : la choisie aussi.
        assert_eq!(follow(&avant, &cards(&[0, 1, 2, 3]), 1), 2);
        // Plus aucune carte.
        assert_eq!(follow(&avant, &cards(&[]), 1), 0);

        // Par l'application : les espaces relus après la fermeture du 3.
        let mut app = App::boot_with(
            std::path::PathBuf::from("/tmp/hyprdesk-apercu-tests/config.lua"),
            true,
        )
        .0;
        app.overview = Some(Overview::new(
            Id::unique(),
            "A".into(),
            Fade {
                from: 1.0,
                to: 1.0,
                start: Instant::now(),
                dur: std::time::Duration::ZERO,
            },
        ));
        let ws = |id: i64| crate::hypr::Workspace {
            id,
            name: format!("Projet {id}"),
            monitor: "A".into(),
            windows: 1,
            fullscreen: false,
            layout: String::new(),
            local: None,
        };
        app.workspaces = (1..=4).map(ws).collect();
        app.overview.as_mut().unwrap().selected = 2;
        let _ = app.update(Msg::Hypr(crate::hypr::Update::Workspaces(
            [1, 2, 4].map(ws).to_vec(),
        )));
        assert_eq!(app.overview.as_ref().unwrap().selected, 2);
        assert_eq!(app.overview_cards()[2].id, 4);
    }

    /// Un déplacement déposé se propose à l'annulation ; Échap interrompt
    /// le glisser sans fermer l'écran (HIG DAT-12).
    #[test]
    fn le_depot_s_annule_et_echap_interrompt_le_glisser() {
        let mut app = App::boot_with(
            std::path::PathBuf::from("/tmp/hyprdesk-apercu-tests/config.lua"),
            true,
        )
        .0;
        app.monitors = vec![crate::hypr::Monitor {
            dpms_off: false,
            name: "A".into(),
            width: 1440,
            height: 900,
            workspace: "Projet 1".into(),
            base: String::new(),
            focused: true,
            scale: 1.0,
            reserved: (0.0, 0.0, 0.0, 0.0),
            universe: None,
            x: 0.0,
            y: 0.0,
        }];
        let win = Id::unique();
        app.overview = Some(Overview::new(
            win,
            "A".into(),
            Fade {
                from: 1.0,
                to: 1.0,
                start: Instant::now(),
                dur: std::time::Duration::ZERO,
            },
        ));
        app.workspaces = (1..=2)
            .map(|id| crate::hypr::Workspace {
                id,
                name: format!("Projet {id}"),
                monitor: "A".into(),
                windows: 1,
                fullscreen: false,
                layout: String::new(),
                local: None,
            })
            .collect();
        app.ws_geos = vec![crate::hypr::WindowGeo {
            address: "0x6".into(),
            class: "kitty".into(),
            title: "zsh".into(),
            workspace: "Projet 1".into(),
            floating: false,
            rect: (0, 0, 800, 600),
            fullscreen: false,
        }];
        let surface = app.overview_surface(app.overview.as_ref().unwrap());
        let cards = app.overview_layout(surface);
        let (r0, _) = cards[0];
        let (r1, _) = cards[1];
        let press = Press {
            card: 0,
            window: Some(Win {
                address: "0x6".into(),
                class: "kitty".into(),
                title: "zsh".into(),
            }),
            start: r0.center(),
            title: false,
        };
        app.cursor.insert(win, r1.center());
        // Échap pendant le glisser : le geste cesse, l'écran reste ouvert.
        app.overview.as_mut().unwrap().press = Some(press.clone());
        let _ = app.overview_key(&keyboard::Key::Named(keyboard::key::Named::Escape), false);
        let o = app.overview.as_ref().unwrap();
        assert!(o.press.is_none());
        assert_eq!(o.visibility.to, 1.0, "l'écran reste ouvert");
        let _ = app.overview_release();
        assert!(
            app.overview.as_ref().unwrap().undo.is_none(),
            "rien de déposé"
        );
        // Déposée sur l'espace 2 : « Annuler » la ramène à l'espace 1.
        app.overview.as_mut().unwrap().press = Some(press);
        let _ = app.overview_release();
        assert_eq!(
            app.overview.as_ref().unwrap().undo,
            Some(MoveUndo {
                address: "0x6".into(),
                name: "zsh".into(),
                from: "Projet 1".into(),
                to: "Projet 2".into(),
            })
        );
        let _ = app.overview_update(OMsg::Undo);
        assert!(app.overview.as_ref().unwrap().undo.is_none());
    }
}
