//! Exposé (MLG-363, `hyprdesk expose [all]`) : toutes les fenêtres de l'espace
//! courant de l'écran actif en vignettes, disposées sans recouvrement (`all` :
//! tous les espaces, une section titrée par espace). Plein écran sur le calque
//! overlay, clavier exclusif, comme l'écran des espaces. Un clic ou Entrée
//! affiche la fenêtre, les flèches choisissent, la frappe filtre par titre ou
//! application, Échap efface le filtre puis referme. À l'entrée, chaque
//! vignette part de la place réelle de sa fenêtre (et y revient à la sortie) ;
//! en mouvement réduit, le fondu seul. La logique (disposition, filtre,
//! voisin) est dans `crate::expose`.

use std::collections::HashMap;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use iced::widget::{Space, column, container, image, mouse_area, row, stack, text};
use iced::window::Id;
use iced::{
    Alignment, Border, Color, Element, Length, Point, Shadow, Size, Task, Vector, keyboard,
};
use iced_layershell::reexport::{
    Anchor as LsAnchor, KeyboardInteractivity, Layer, NewLayerShellSettings, OutputOption,
};

use super::{App, Fade, IconImg, Msg, color};
use crate::expose::{self as ex, Dir, Slot};
use crate::ui::tokens::Shown as _;

pub const NAMESPACE: &str = "hyprdesk-expose";

/// Marges de la zone des vignettes.
const SIDE: f32 = 48.0;
const TOP_H: f32 = 104.0;
const HINTS_H: f32 = 56.0;
/// Écart entre vignettes, hauteur du titre sous chacune.
const GAP: f32 = 28.0;
const LABEL_H: f32 = 34.0;
/// Titre d'une section (mode `all`).
const SECTION_H: f32 = 30.0;
/// Icône d'une vignette sans capture, icône du titre.
const ICON: f32 = 64.0;
const LABEL_ICON: f32 = 16.0;
/// Captures en même temps, et attente au plus d'une capture : au-delà, la
/// vignette garde son icône.
const SHOTS_AT_ONCE: usize = 6;
const SHOT_LIMIT: Duration = Duration::from_secs(2);
/// Rangée des espaces de l'écran, en haut : largeur d'une carte au plus,
/// écart, marge au-dessus et au-dessous.
const STRIP_MAX_W: f32 = 132.0;
const STRIP_GAP: f32 = 14.0;
const STRIP_PAD: f32 = 14.0;
/// Opacité de la vignette glissée : ce qu'il y a dessous reste lisible.
const DRAG_OPACITY: f32 = 0.72;

/// Vignettes placées : (indice dans `Expose::wins`, place).
pub(super) type Thumbs = Vec<(usize, Slot)>;
/// Titres de section (mode `all`) : (espace, place du titre).
pub(super) type Titles = Vec<(String, Slot)>;

pub struct Expose {
    pub win: Id,
    /// Écran où l'Exposé s'affiche (celui qui a le focus à l'ouverture).
    pub monitor: String,
    /// Tous les espaces (sections), sinon l'espace affiché de l'écran.
    pub all: bool,
    /// Fenêtres lues à l'ouverture, dans l'ordre du focus.
    pub wins: Vec<ex::Win>,
    /// Fenêtres pas encore lues (la surface s'ouvre aussitôt).
    pub loading: bool,
    /// Filtre tapé.
    pub query: String,
    /// Fenêtre choisie (indice dans `wins`).
    pub selected: Option<usize>,
    /// Entrée (0 → 1) et sortie (→ 0) : vignettes et fond suivent.
    pub visibility: Fade,
    /// Captures reçues, par adresse de fenêtre (figées à l'ouverture).
    pub shots: HashMap<String, image::Handle>,
    /// Ce qui manque aux captures (`grim` absent), dit au pied de l'écran.
    pub note: Option<String>,
    /// Vignette pressée : son indice et le point de départ du glisser (lu
    /// au premier mouvement du pointeur).
    pub press: Option<(usize, Option<Point>)>,
    /// Dernière fenêtre déposée sur un autre espace, à annuler.
    pub undo: Option<super::overview::MoveUndo>,
}

#[derive(Debug, Clone)]
pub enum ExMsg {
    Loaded(Vec<ex::Win>),
    /// Capture d'une fenêtre (surface, adresse) ; `None` : échec, l'icône
    /// reste.
    Shot(Id, String, Option<image::Handle>),
    /// Fenêtre affichée (Entrée, ou clic relâché sans glisser).
    Pick(usize),
    /// Pressé sur une vignette : clic ou début d'un glisser vers un espace.
    Grab(usize),
    /// Clic sur une carte de la rangée : cet espace est affiché.
    Space(String),
    /// Ramener la fenêtre déposée sur son espace ; oublier le dépôt.
    Undo,
    UndoClose,
    /// Survol d'une vignette : elle devient le choix.
    Hover(usize),
    /// Clic sur le fond : l'Exposé se referme.
    Dismiss,
}

impl Expose {
    pub(super) fn new(win: Id, monitor: String, all: bool, visibility: Fade) -> Self {
        Expose {
            win,
            monitor,
            all,
            wins: Vec::new(),
            loading: true,
            query: String::new(),
            selected: None,
            visibility,
            shots: HashMap::new(),
            note: None,
            press: None,
            undo: None,
        }
    }

    pub(super) fn animating(&self, now: Instant) -> bool {
        !self.visibility.done(now)
    }

    /// Fenêtres qui répondent au filtre (indices dans `wins`).
    pub(super) fn shown(&self) -> Vec<usize> {
        ex::filter(&self.wins, &self.query)
    }
}

impl App {
    /// `hyprdesk expose [all]` : ouvre l'Exposé, ou le referme (la même
    /// commande, comme l'écran des espaces).
    pub(super) fn expose_toggle(&mut self, all: bool) -> Task<Msg> {
        if self.expose.is_some() {
            return self.close_expose();
        }
        let monitor = self
            .monitors
            .iter()
            .find(|m| m.focused)
            .or_else(|| self.monitors.first())
            .map(|m| m.name.clone())
            .unwrap_or_default();
        let win = Id::unique();
        self.expose = Some(Expose::new(
            win,
            monitor.clone(),
            all,
            Fade {
                from: 0.0,
                to: 1.0,
                start: Instant::now(),
                dur: crate::ui::tokens::duration(220),
            },
        ));
        let output = if monitor.is_empty() {
            OutputOption::Active
        } else {
            OutputOption::OutputName(monitor)
        };
        Task::batch([
            // Une seule surface à clavier exclusif à la fois.
            self.close_switcher(),
            self.close_force_quit(),
            self.close_islands(),
            self.close_quicklook(),
            self.destroy_overview(),
            Task::done(Msg::NewLayerShell {
                settings: NewLayerShellSettings {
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
            Task::perform(
                async move {
                    tokio::task::spawn_blocking(|| {
                        hyprpanel_core::ipc::query_json("clients")
                            .map(|v| ex::parse(&v))
                            .unwrap_or_default()
                    })
                    .await
                    .unwrap_or_default()
                },
                |l| Msg::Expose(ExMsg::Loaded(l)),
            ),
            Task::done(Msg::Frame),
        ])
    }

    /// Sortie : les vignettes reviennent à leur fenêtre, puis la surface part.
    pub(super) fn close_expose(&mut self) -> Task<Msg> {
        let duration = crate::ui::tokens::duration(180);
        let Some(e) = self.expose.as_mut() else {
            return Task::none();
        };
        if duration.is_zero() {
            return self.destroy_expose();
        }
        let now = Instant::now();
        if e.visibility.to == 0.0 {
            return Task::none();
        }
        e.visibility = Fade {
            from: e.visibility.value(now),
            to: 0.0,
            start: now,
            dur: duration,
        };
        Task::done(Msg::Frame)
    }

    pub(super) fn destroy_expose(&mut self) -> Task<Msg> {
        match self.expose.take() {
            Some(e) => iced::window::close(e.win),
            None => Task::none(),
        }
    }

    /// Solde la sortie : surface fermée à la fin du mouvement.
    pub(super) fn expose_frame(&mut self) -> Task<Msg> {
        let now = Instant::now();
        if self
            .expose
            .as_ref()
            .is_some_and(|e| e.visibility.to == 0.0 && e.visibility.done(now))
        {
            return self.destroy_expose();
        }
        Task::none()
    }

    pub(super) fn expose_animating(&self) -> bool {
        self.expose
            .as_ref()
            .is_some_and(|e| e.animating(Instant::now()))
    }

    /// Espace montré par l'Exposé d'un écran : son espace normal (sous un
    /// spécial ouvert par-dessus), sinon l'affiché.
    fn expose_workspace(&self, monitor: &str) -> Option<String> {
        self.monitors.iter().find(|m| m.name == monitor).map(|m| {
            if !m.base.is_empty() {
                m.base.clone()
            } else {
                m.workspace.clone()
            }
        })
    }

    /// Zones réservées en haut et en bas de l'écran (barre, dock) : la tête
    /// et l'aide se posent en deçà, comme sur l'écran des espaces.
    fn expose_insets(&self, e: &Expose) -> (f32, f32) {
        self.monitors
            .iter()
            .find(|m| m.name == e.monitor)
            .map(|m| (m.reserved.1.max(0.0), m.reserved.3.max(0.0)))
            .unwrap_or_default()
    }

    fn expose_surface(&self, e: &Expose) -> Size {
        self.sizes
            .get(&e.win)
            .copied()
            .or_else(|| {
                self.monitors
                    .iter()
                    .find(|m| m.name == e.monitor)
                    .map(|m| Size::new(m.width as f32, m.height as f32))
            })
            .unwrap_or(Size::new(1280.0, 800.0))
    }

    /// Rangée des espaces de l'écran, en haut : noms, places des cartes, et
    /// hauteur qu'elle réserve. Une seule définition pour la vue et le dépôt.
    pub(super) fn expose_strip(&self, e: &Expose) -> (Vec<String>, Vec<Slot>, f32) {
        let shown = self.expose_workspace(&e.monitor);
        let names = ex::strip_spaces(
            self.workspaces
                .iter()
                .map(|w| (w.name.as_str(), w.monitor.as_str())),
            &e.monitor,
            shown.as_deref(),
        );
        if names.is_empty() {
            return (names, Vec::new(), 0.0);
        }
        let surface = self.expose_surface(e);
        let (top, _) = self.expose_insets(e);
        let aspect = surface.width / surface.height.max(1.0);
        let slots: Vec<Slot> = ex::strip(
            (surface.width - 2.0 * SIDE).max(1.0),
            top + STRIP_PAD,
            names.len(),
            STRIP_MAX_W,
            aspect,
            STRIP_GAP,
        )
        .into_iter()
        .map(|s| Slot::new(s.x + SIDE, s.y, s.w, s.h))
        .collect();
        let h = slots.first().map_or(0.0, |s| s.h) + 2.0 * STRIP_PAD;
        (names, slots, h)
    }

    /// Glisser en cours : la vignette pressée et son décalage, une fois le
    /// seuil du clic dépassé.
    fn expose_dragging(&self, e: &Expose) -> Option<(usize, Vector)> {
        let (i, start) = e.press?;
        let cur = self.cursor.get(&e.win).copied()?;
        let start = start?;
        (cur.distance(start) > super::DRAG_THRESHOLD)
            .then(|| (i, Vector::new(cur.x - start.x, cur.y - start.y)))
    }

    /// Pointeur pendant un pressé : le premier mouvement fixe le départ du
    /// glisser.
    pub(super) fn expose_cursor(&mut self, id: Id, p: Point) {
        if let Some(e) = self.expose.as_mut()
            && e.win == id
            && let Some((_, start @ None)) = e.press.as_mut()
        {
            *start = Some(p);
        }
    }

    /// Relâché après un pressé sur une vignette : sans glisser, la fenêtre
    /// est affichée ; déposée sur une carte d'un autre espace, elle y part
    /// (sans y aller), son départ se propose à l'annulation.
    pub(super) fn expose_release(&mut self) -> Task<Msg> {
        let Some((i, start)) = self.expose.as_mut().and_then(|e| e.press.take()) else {
            return Task::none();
        };
        let Some(e) = self.expose.as_ref() else {
            return Task::none();
        };
        let cur = self.cursor.get(&e.win).copied();
        let moved =
            matches!((start, cur), (Some(s), Some(c)) if c.distance(s) > super::DRAG_THRESHOLD);
        if !moved {
            return self.expose_update(ExMsg::Pick(i));
        }
        let (Some(w), Some(cur)) = (e.wins.get(i), cur) else {
            return Task::none();
        };
        let (names, slots, _) = self.expose_strip(e);
        let Some(to) = ex::drop_target(&slots, &names, &w.workspace, cur.x, cur.y) else {
            return Task::none();
        };
        let undo = super::overview::MoveUndo {
            address: w.address.clone(),
            name: w.label().to_string(),
            from: w.workspace.clone(),
            to: to.clone(),
        };
        let address = w.address.clone();
        if let Some(e) = self.expose.as_mut() {
            e.wins[i].workspace = to.clone();
            e.undo = Some(undo);
        }
        self.expose_reselect();
        super::overview::move_task(address, to)
    }

    /// Places des vignettes : (indice dans `wins`, place) des fenêtres
    /// filtrées, et les titres de section (mode `all`) avec leur bande.
    /// Une seule définition pour la vue, le clavier et les essais.
    pub(super) fn expose_layout(&self) -> (Thumbs, Titles) {
        match &self.expose {
            Some(e) => self.expose_layout_of(e, e.shown()),
            None => (Vec::new(), Vec::new()),
        }
    }

    /// Places des fenêtres `shown` (indices dans `wins`), filtre mis à part.
    fn expose_layout_of(&self, e: &Expose, shown: Vec<usize>) -> (Thumbs, Titles) {
        let surface = self.expose_surface(e);
        let (top, bottom) = self.expose_insets(e);
        let (_, _, strip_h) = self.expose_strip(e);
        let top = top + strip_h;
        let area = Slot::new(
            SIDE,
            top + TOP_H,
            (surface.width - 2.0 * SIDE).max(1.0),
            (surface.height - top - TOP_H - bottom - HINTS_H).max(1.0),
        );
        if !e.all {
            let ws = self.expose_workspace(&e.monitor);
            let mine: Vec<usize> = shown
                .into_iter()
                .filter(|&i| Some(&e.wins[i].workspace) == ws.as_ref())
                .collect();
            let rects: Vec<_> = mine.iter().map(|&i| e.wins[i].rect).collect();
            let slots = ex::layout(&rects, area, GAP, LABEL_H);
            return (mine.into_iter().zip(slots).collect(), Vec::new());
        }
        let sub: Vec<ex::Win> = shown.iter().map(|&i| e.wins[i].clone()).collect();
        let sections = ex::sections(&sub);
        let counts: Vec<usize> = sections.iter().map(|(_, l)| l.len()).collect();
        let bands = ex::bands(area, &counts, SECTION_H, GAP);
        let mut out = Vec::new();
        let mut titles = Vec::new();
        for ((name, list), band) in sections.iter().zip(bands) {
            let rects: Vec<_> = list.iter().map(|&j| sub[j].rect).collect();
            for (&j, slot) in list.iter().zip(ex::layout(&rects, band, GAP, LABEL_H)) {
                out.push((shown[j], slot));
            }
            titles.push((
                name.clone(),
                Slot::new(band.x, band.y - SECTION_H, band.w, SECTION_H),
            ));
        }
        (out, titles)
    }

    /// Fenêtres reçues : la plus récemment active (de l'espace montré) est
    /// choisie.
    pub(super) fn expose_update(&mut self, m: ExMsg) -> Task<Msg> {
        match m {
            ExMsg::Loaded(l) => {
                if let Some(e) = self.expose.as_mut() {
                    e.wins = l;
                    e.loading = false;
                }
                self.expose_reselect();
                self.expose_capture()
            }
            ExMsg::Shot(win, address, shot) => {
                if let (Some(e), Some(shot)) = (self.expose.as_mut(), shot)
                    && e.win == win
                {
                    e.shots.insert(address, shot);
                }
                Task::none()
            }
            ExMsg::Hover(i) => {
                if let Some(e) = self.expose.as_mut()
                    && e.visibility.to > 0.0
                {
                    e.selected = Some(i);
                }
                Task::none()
            }
            ExMsg::Pick(i) => {
                let Some(address) = self
                    .expose
                    .as_ref()
                    .and_then(|e| e.wins.get(i))
                    .map(|w| w.address.clone())
                else {
                    return Task::none();
                };
                if let Some(e) = self.expose.as_mut() {
                    e.selected = Some(i);
                }
                let close = self.close_expose();
                Task::batch([super::overview::focus_window_task(address), close])
            }
            ExMsg::Grab(i) => {
                if let Some(e) = self.expose.as_mut()
                    && e.visibility.to > 0.0
                {
                    e.press = Some((i, None));
                    e.selected = Some(i);
                }
                Task::none()
            }
            ExMsg::Space(name) => {
                let close = self.close_expose();
                Task::batch([super::overview::focus_task(name), close])
            }
            ExMsg::Undo => {
                let Some(u) = self.expose.as_mut().and_then(|e| e.undo.take()) else {
                    return Task::none();
                };
                if let Some(e) = self.expose.as_mut()
                    && let Some(w) = e.wins.iter_mut().find(|w| w.address == u.address)
                {
                    w.workspace = u.from.clone();
                }
                self.expose_reselect();
                super::overview::move_task(u.address, u.from)
            }
            ExMsg::UndoClose => {
                if let Some(e) = self.expose.as_mut() {
                    e.undo = None;
                }
                Task::none()
            }
            ExMsg::Dismiss => self.close_expose(),
        }
    }

    /// Captures des fenêtres placées (filtre mis à part : il change ensuite),
    /// en parallèle et hors du fil de l'interface, à l'échelle de leur
    /// vignette. Sans `grim`, aucune : les icônes restent et le pied le dit.
    fn expose_capture(&mut self) -> Task<Msg> {
        let Some(e) = self.expose.as_ref() else {
            return Task::none();
        };
        let note = ex::missing_note(crate::launch::executable);
        let plan = if note.is_some() {
            Vec::new()
        } else {
            let all: Vec<usize> = (0..e.wins.len()).collect();
            let (placed, _) = self.expose_layout_of(e, all);
            let out = self
                .monitors
                .iter()
                .find(|m| m.name == e.monitor)
                .map_or(1.0, |m| m.scale);
            ex::capture_plan(&e.wins, &placed, out)
        };
        let win = e.win;
        let tasks: Vec<Task<Msg>> = plan
            .into_iter()
            .map(|(i, args)| {
                let address = e.wins[i].address.clone();
                Task::perform(shot(args), move |h| {
                    Msg::Expose(ExMsg::Shot(win, address.clone(), h))
                })
            })
            .collect();
        if let Some(e) = self.expose.as_mut() {
            e.note = note;
        }
        Task::batch(tasks)
    }

    /// Choix gardé s'il reste montré, sinon la première vignette (ordre du
    /// focus : la fenêtre active d'abord).
    fn expose_reselect(&mut self) {
        let shown: Vec<usize> = self.expose_layout().0.iter().map(|(i, _)| *i).collect();
        if let Some(e) = self.expose.as_mut()
            && !e.selected.is_some_and(|s| shown.contains(&s))
        {
            e.selected = shown.iter().copied().min_by_key(|&i| e.wins[i].focus);
        }
    }

    /// Clavier : flèches = voisine, Tab/Maj+Tab = suivante/précédente,
    /// Entrée = afficher, frappe = filtre, Retour arrière efface une lettre,
    /// Échap efface le filtre puis referme.
    pub(super) fn expose_key(&mut self, key: &keyboard::Key) -> Task<Msg> {
        use keyboard::key::Named;
        let Some(e) = self.expose.as_ref() else {
            return Task::none();
        };
        if e.visibility.to == 0.0 {
            return Task::none();
        }
        // Vignette saisie : Échap interrompt le glisser, l'Exposé reste ; le
        // relâché ne dépose plus rien.
        if e.press.is_some() {
            if matches!(key, keyboard::Key::Named(Named::Escape))
                && let Some(e) = self.expose.as_mut()
            {
                e.press = None;
            }
            return Task::none();
        }
        let dir = match key {
            keyboard::Key::Named(Named::ArrowLeft) => Some(Dir::Left),
            keyboard::Key::Named(Named::ArrowRight) => Some(Dir::Right),
            keyboard::Key::Named(Named::ArrowUp) => Some(Dir::Up),
            keyboard::Key::Named(Named::ArrowDown) => Some(Dir::Down),
            _ => None,
        };
        if let Some(dir) = dir {
            let (slots, _) = self.expose_layout();
            let selected = e.selected;
            let from = slots.iter().position(|(i, _)| Some(*i) == selected);
            let places: Vec<Slot> = slots.iter().map(|(_, s)| *s).collect();
            let to = match from {
                Some(f) => ex::neighbour(&places, f, dir).map(|k| slots[k].0),
                None => slots.first().map(|(i, _)| *i),
            };
            if let (Some(to), Some(e)) = (to, self.expose.as_mut()) {
                e.selected = Some(to);
            }
            return Task::none();
        }
        match key {
            keyboard::Key::Named(Named::Escape) => {
                if e.query.is_empty() {
                    return self.close_expose();
                }
                if let Some(e) = self.expose.as_mut() {
                    e.query.clear();
                }
                self.expose_reselect();
                Task::none()
            }
            keyboard::Key::Named(Named::Enter) => match e.selected {
                Some(i) => self.expose_update(ExMsg::Pick(i)),
                None => Task::none(),
            },
            keyboard::Key::Named(Named::Tab) => {
                let order: Vec<usize> = self.expose_layout().0.iter().map(|(i, _)| *i).collect();
                if order.is_empty() {
                    return Task::none();
                }
                let n = order.len();
                let at = order.iter().position(|&i| Some(i) == e.selected);
                let next = match (at, self.mods.shift()) {
                    (None, _) => 0,
                    (Some(a), false) => (a + 1) % n,
                    (Some(a), true) => (a + n - 1) % n,
                };
                if let Some(e) = self.expose.as_mut() {
                    e.selected = Some(order[next]);
                }
                Task::none()
            }
            keyboard::Key::Named(Named::Backspace) => {
                if let Some(e) = self.expose.as_mut() {
                    e.query.pop();
                }
                self.expose_reselect();
                Task::none()
            }
            keyboard::Key::Named(Named::Space) => self.expose_type(" "),
            keyboard::Key::Character(c) => {
                if self.mods.control() || self.mods.alt() || self.mods.logo() {
                    return Task::none();
                }
                let c = c.to_string();
                self.expose_type(&c)
            }
            _ => Task::none(),
        }
    }

    fn expose_type(&mut self, s: &str) -> Task<Msg> {
        if let Some(e) = self.expose.as_mut() {
            // Une espace en tête ne filtre rien.
            if !(e.query.is_empty() && s.trim().is_empty()) {
                e.query.push_str(s);
            }
        }
        self.expose_reselect();
        Task::none()
    }

    pub(super) fn view_expose(&self) -> Element<'_, Msg> {
        let Some(e) = &self.expose else {
            return Space::new().into();
        };
        let th = &self.cfg.general.theme;
        let now = Instant::now();
        let alpha = e.visibility.value(now).clamp(0.0, 1.0);
        let fg = color(th.fg, alpha);
        let dim = color(crate::theme::readable(th.fg, th.bg, th.accent).dim, alpha);
        let accent = color(th.accent, alpha);
        // Fond : le bureau s'assombrit ; transparence réduite : presque opaque.
        let veil = if crate::ui::tokens::reduced_transparency() {
            0.94
        } else {
            0.66
        };
        let bg = color(th.bg, veil * alpha);
        let card_bg = color(
            th.bg,
            th.shown(crate::config::Place::Menus).opacity.max(0.9) * alpha,
        );
        let ts = crate::ui::tokens::ts;
        let surface = self.expose_surface(e);
        let (slots, titles) = self.expose_layout();
        let origin = self
            .monitors
            .iter()
            .find(|m| m.name == e.monitor)
            .map(|m| (m.x as i32, m.y as i32))
            .unwrap_or_default();
        let ws = self.expose_workspace(&e.monitor);
        let still = crate::ui::tokens::motion().reduced;
        let insets = self.expose_insets(e);
        let (strip_names, strip_slots, strip_h) = self.expose_strip(e);
        let dragging = self.expose_dragging(e);
        let target = dragging.and_then(|(i, _)| {
            let w = e.wins.get(i)?;
            let cur = self.cursor.get(&e.win)?;
            ex::drop_target(&strip_slots, &strip_names, &w.workspace, cur.x, cur.y)
        });

        // Tête : titre et filtre.
        let title = if e.all {
            crate::i18n::tr("Toutes les fenêtres").to_string()
        } else {
            match ws.as_deref() {
                Some(w) => crate::tr!("Fenêtres de l'espace {ws}", ws = w),
                None => crate::i18n::tr("Fenêtres").to_string(),
            }
        };
        let filter: Element<'_, Msg> = if e.query.is_empty() {
            text(crate::i18n::tr(
                "Tapez pour filtrer par titre ou application",
            ))
            .font(self.font)
            .size(ts(13.0))
            .color(dim)
            .into()
        } else {
            row![
                text(e.query.clone())
                    .font(self.font)
                    .size(ts(15.0))
                    .color(fg),
                text(crate::tr!("{n} fenêtre(s)", n = slots.len()))
                    .font(self.font)
                    .size(ts(12.0))
                    .color(dim),
            ]
            .spacing(12)
            .align_y(Alignment::Center)
            .into()
        };
        let head = container(
            column![
                text(title).font(self.title_font()).size(ts(22.0)).color(fg),
                filter
            ]
            .spacing(8)
            .align_x(Alignment::Center),
        )
        .height(TOP_H)
        .center_y(TOP_H)
        .center_x(Length::Fill);

        // Pied : aide du clavier, et ce qui manque aux aperçus.
        let mut foot = column![
            text(crate::i18n::tr(
                "Flèches : choisir · Entrée : afficher · Glisser sur un espace : déplacer · Échap : fermer",
            ))
            .font(self.font)
            .size(ts(12.0))
            .color(dim)
        ]
        .spacing(4)
        .align_x(Alignment::Center);
        if let Some(note) = &e.note {
            foot = foot.push(text(note.clone()).font(self.font).size(ts(12.0)).color(dim));
        }
        // Fenêtre déposée sur un espace : « Annuler » prend la place de l'aide.
        let foot: Element<'_, Msg> = match &e.undo {
            Some(u) => mouse_area(
                container(super::search::notice_row(
                    self,
                    "edit-undo",
                    crate::tr!(
                        "« {name} » déplacée vers l'espace {to}",
                        name = truncate(&u.name, 40),
                        to = u.to
                    ),
                    Some((
                        crate::i18n::tr("Annuler le déplacement").to_string(),
                        Msg::Expose(ExMsg::Undo),
                    )),
                    fg,
                    dim,
                    Msg::Expose(ExMsg::UndoClose),
                    "Fermer",
                ))
                .max_width(560),
            )
            .on_press(Msg::Noop)
            .into(),
            None => foot.into(),
        };
        let hints = container(foot)
            .height(HINTS_H)
            .center_y(HINTS_H)
            .center_x(Length::Fill);

        // État vide : rien sur l'espace, ou rien ne répond au filtre.
        let empty: Option<String> = if e.loading || !slots.is_empty() {
            None
        } else if e.query.is_empty() {
            Some(if e.all {
                crate::i18n::tr("Aucune fenêtre ouverte").to_string()
            } else {
                crate::i18n::tr("Aucune fenêtre sur cet espace").to_string()
            })
        } else {
            Some(crate::tr!(
                "Aucune fenêtre ne répond à « {q} »",
                q = e.query.trim()
            ))
        };
        let middle: Element<'_, Msg> = match empty {
            Some(msg) => container(text(msg).font(self.font).size(ts(15.0)).color(dim))
                .center(Length::Fill)
                .into(),
            None => Space::new().width(Length::Fill).height(Length::Fill).into(),
        };

        let base = mouse_area(
            container(column![Space::new().height(strip_h), head, middle, hints])
                .width(Length::Fill)
                .height(Length::Fill)
                .padding(iced::Padding {
                    top: insets.0,
                    bottom: insets.1,
                    ..iced::Padding::ZERO
                })
                .style(move |_| container::Style {
                    background: Some(bg.into()),
                    ..Default::default()
                }),
        )
        .on_press(Msg::Expose(ExMsg::Dismiss));
        let mut layers = stack![base];

        let at = |s: Slot| iced::Padding {
            top: s.y.max(0.0),
            left: s.x.max(0.0),
            right: (surface.width - s.x - s.w).max(0.0),
            bottom: (surface.height - s.y - s.h).max(0.0),
        };
        for (name, band) in &titles {
            let label = crate::tr!("Espace {ws}", ws = self.ws_label(name));
            layers = layers.push(
                container(
                    container(text(label).font(self.font).size(ts(13.0)).color(dim))
                        .width(band.w)
                        .height(band.h)
                        .center_y(band.h),
                )
                .width(Length::Fill)
                .height(Length::Fill)
                .padding(at(*band)),
            );
        }

        let radius = super::design::RADIUS;
        // Rangée des espaces : l'espace montré au bord de l'accent, celui que
        // vise un glisser en surbrillance ; un clic l'affiche.
        for (name, card) in strip_names.iter().zip(&strip_slots) {
            let current = ws.as_ref() == Some(name);
            let aimed = target.as_ref() == Some(name);
            let count = e.wins.iter().filter(|w| &w.workspace == name).count();
            let border = if aimed {
                Border::default().rounded(radius).width(3).color(accent)
            } else if current {
                Border::default().rounded(radius).width(2).color(Color {
                    a: 0.7 * alpha,
                    ..accent
                })
            } else {
                Border::default().rounded(radius).width(1).color(Color {
                    a: 0.14 * alpha,
                    ..fg
                })
            };
            let fill = if aimed {
                color(th.accent, 0.28 * alpha)
            } else {
                card_bg
            };
            let mut label = column![
                text(self.ws_label(name))
                    .font(self.title_font())
                    .size(ts(17.0))
                    .color(fg)
            ]
            .align_x(Alignment::Center)
            .spacing(2);
            if count > 0 {
                label = label.push(
                    text(crate::tr!("{n} fenêtre(s)", n = count))
                        .font(self.font)
                        .size(ts(11.0))
                        .color(dim),
                );
            }
            let tile = mouse_area(
                container(label)
                    .width(card.w)
                    .height(card.h)
                    .center_x(card.w)
                    .center_y(card.h)
                    .style(move |_| container::Style {
                        background: Some(fill.into()),
                        border,
                        ..Default::default()
                    }),
            )
            .on_press(Msg::Expose(ExMsg::Space(name.clone())));
            layers = layers.push(
                container(tile)
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .padding(at(*card)),
            );
        }

        // La vignette glissée passe au-dessus des autres.
        let mut order = slots.clone();
        if let Some((d, _)) = dragging {
            order.sort_by_key(|(i, _)| *i == d);
        }
        for &(i, slot) in &order {
            let w = &e.wins[i];
            // Départ du mouvement : la fenêtre à sa place, si elle est à
            // l'écran ; sinon la vignette apparaît en place, au fondu.
            let visible = ws.as_ref() == Some(&w.workspace);
            let mut place = if still || !visible {
                slot
            } else {
                ex::lerp(ex::on_surface(w.rect, origin), slot, alpha)
            };
            let dragged = dragging.filter(|(d, _)| *d == i).map(|(_, v)| v);
            if let Some(v) = dragged {
                place.x += v.x;
                place.y += v.y;
            }
            let alpha = if dragged.is_some() {
                alpha * DRAG_OPACITY
            } else {
                alpha
            };
            let selected = e.selected == Some(i);
            let img = self
                .class_imgs
                .get(&w.class)
                .copied()
                .unwrap_or(IconImg::None);
            let icon_size = ICON.min(place.w * 0.5).min(place.h * 0.5).max(8.0);
            // Sans icône connue : l'initiale de l'application, jamais une
            // vignette vide.
            let content: Element<'_, Msg> =
                self.img_element(img, icon_size, alpha).unwrap_or_else(|| {
                    text(initial(&w.class))
                        .font(self.title_font())
                        .size(icon_size * 0.6)
                        .color(dim)
                        .into()
                });
            let border = if selected {
                Border::default().rounded(radius).width(3).color(accent)
            } else {
                Border::default().rounded(radius).width(1).color(Color {
                    a: 0.14 * alpha,
                    ..fg
                })
            };
            let card = move |_: &iced::Theme| container::Style {
                background: Some(card_bg.into()),
                border,
                shadow: Shadow {
                    color: Color::from_rgba(0.0, 0.0, 0.0, 0.4 * alpha),
                    offset: Vector::new(0.0, 8.0),
                    blur_radius: 22.0,
                },
                ..Default::default()
            };
            // Capture reçue : l'image de la fenêtre, le bord dessiné
            // par-dessus ; sinon l'icône centrée sur la matière.
            let thumb: Element<'_, Msg> = match e.shots.get(&w.address) {
                Some(h) => stack![
                    container(
                        image(h.clone())
                            .width(place.w)
                            .height(place.h)
                            .content_fit(iced::ContentFit::Fill)
                            .border_radius(radius)
                            .opacity(alpha),
                    )
                    .style(move |t| container::Style {
                        border: Border::default().rounded(radius),
                        ..card(t)
                    }),
                    container(Space::new())
                        .width(place.w)
                        .height(place.h)
                        .style(move |_| container::Style {
                            border,
                            ..Default::default()
                        }),
                ]
                .into(),
                None => container(content)
                    .width(place.w)
                    .height(place.h)
                    .center_x(place.w)
                    .center_y(place.h)
                    .style(card)
                    .into(),
            };
            let thumb = mouse_area(thumb)
                .on_press(Msg::Expose(ExMsg::Grab(i)))
                .on_enter(Msg::Expose(ExMsg::Hover(i)))
                .interaction(iced::mouse::Interaction::Pointer);
            layers = layers.push(
                container(thumb)
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .padding(at(place)),
            );

            // Titre et icône sous la vignette, une fois arrivée.
            let chars = ((slot.w - LABEL_ICON - 8.0) / 7.5).max(6.0) as usize;
            let label = row![
                self.img_element(img, LABEL_ICON, alpha)
                    .unwrap_or_else(|| Space::new().width(LABEL_ICON).height(LABEL_ICON).into()),
                text(truncate(w.label(), chars))
                    .font(self.font)
                    .size(ts(12.0))
                    .color(if selected { fg } else { dim }),
            ]
            .spacing(6)
            .align_y(Alignment::Center);
            let label_slot = Slot::new(slot.x, slot.y + slot.h, slot.w, LABEL_H);
            let label_alpha = if still {
                alpha
            } else {
                ((alpha - 0.6) / 0.4).clamp(0.0, 1.0)
            };
            if label_alpha > 0.0 && dragged.is_none() {
                layers = layers.push(
                    container(
                        container(label)
                            .width(label_slot.w)
                            .height(label_slot.h)
                            .center_x(label_slot.w)
                            .center_y(label_slot.h),
                    )
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .padding(at(label_slot)),
                );
            }
        }
        layers.into()
    }
}

/// Capture d'une fenêtre par `grim` (PNG sur la sortie standard), décodée
/// hors du fil de l'interface ; au plus [`SHOTS_AT_ONCE`] à la fois, abandon
/// après [`SHOT_LIMIT`].
async fn shot(args: Vec<String>) -> Option<image::Handle> {
    static SLOTS: OnceLock<tokio::sync::Semaphore> = OnceLock::new();
    let _permit = SLOTS
        .get_or_init(|| tokio::sync::Semaphore::new(SHOTS_AT_ONCE))
        .acquire()
        .await
        .ok()?;
    let run = tokio::process::Command::new("grim")
        .args(&args)
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true)
        .output();
    let out = tokio::time::timeout(SHOT_LIMIT, run)
        .await
        .ok()?
        .ok()
        .filter(|o| o.status.success() && !o.stdout.is_empty())?;
    let rgba = tokio::task::spawn_blocking(move || {
        ::image::load_from_memory_with_format(&out.stdout, ::image::ImageFormat::Png)
            .ok()
            .map(|i| i.to_rgba8())
    })
    .await
    .ok()??;
    Some(image::Handle::from_rgba(
        rgba.width(),
        rgba.height(),
        rgba.into_raw(),
    ))
}

/// Initiale d'une classe de fenêtre (« org.gnome.Nautilus » → « N »).
fn initial(class: &str) -> String {
    class
        .rsplit('.')
        .next()
        .and_then(|s| s.chars().find(|c| c.is_alphanumeric()))
        .map(|c| c.to_uppercase().collect())
        .unwrap_or_else(|| "?".into())
}

fn truncate(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_string();
    }
    let cut: String = s.chars().take(max.saturating_sub(1)).collect();
    format!("{cut}…")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn initiale_et_coupe() {
        assert_eq!(initial("org.gnome.Nautilus"), "N");
        assert_eq!(initial("code-oss"), "C");
        assert_eq!(initial(""), "?");
        assert_eq!(truncate("abcdef", 4), "abc…");
        assert_eq!(truncate("abc", 4), "abc");
    }
}
