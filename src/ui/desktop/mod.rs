//! Le bureau : la surface d'un écran qui porte les icônes, sous les fenêtres.
//!
//! C'est aussi celle du fond d'écran : au repos elle ne montre que lui ; en
//! mode desktop, les icônes et les widgets y paraissent en fondu. Du cœur :
//! ce n'est pas un plugin. Sa page de Réglages et les coins actifs sont dans
//! `plugins/desktop.rs`.
//!
//! Tout l'état du bureau tient dans [`State`] (`App::desk`), ses messages
//! dans [`DMsg`] (`Msg::Desk`), traités par `App::desk_update`.
//!
//! - `surface` : le bureau d'un écran — fond, voile, icônes, widgets ;
//! - `view` : le dessin des icônes ;
//! - `grid` : leurs cases, le clavier ;
//! - `selection` : icônes choisies, lasso ;
//! - `drop` : dépôts et changements de case ;
//! - `bridge` : glissés de et vers HyprFiles ;
//! - `ghost` : ce qu'on glisse, au-dessus des fenêtres ;
//! - `layout` : la disposition des widgets, sans chevauchement.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use iced::window::Id;
use iced::{Point, Task};

use super::{App, DOUBLE_CLICK, DRAG_THRESHOLD, IconImg, Msg};
use crate::launch;

mod bridge;
mod drop;
mod ghost;
mod grid;
pub(in crate::ui) mod layout;
mod selection;
mod surface;
mod view;

pub(in crate::ui) use ghost::FILES_GHOST_TICK;

/// Relevé du dossier Bureau : au plus une fois par ce délai.
const FOLDER_EVERY: Duration = Duration::from_secs(2);

/// État du bureau, tous écrans confondus.
#[derive(Default)]
pub(in crate::ui) struct State {
    /// Icônes résolues, alignées sur `cfg.icons`.
    pub(in crate::ui) icons: Vec<launch::Resolved>,
    /// Leurs images, dans le même ordre.
    pub(in crate::ui) imgs: Vec<IconImg>,
    /// Icône courante : celle des flèches, d'Entrée, d'Espace et du menu.
    pub(in crate::ui) selected: Option<(Id, usize)>,
    /// Icônes choisies sur la surface de `selected` (MLG-511), et l'ancre
    /// de Maj+clic : voir `selection`.
    pub(in crate::ui) picked: HashSet<usize>,
    pub(in crate::ui) anchor: Option<usize>,
    /// Lasso tracé sur le fond.
    pub(in crate::ui) lasso: Option<selection::DeskLasso>,
    /// Icône survolée.
    pub(in crate::ui) hovered: Option<(Id, usize)>,
    /// Icône tenue par la souris.
    pub(in crate::ui) drag: Option<Drag>,
    /// Dernier clic sur une icône (surface, icône, instant) : double clic.
    pub(in crate::ui) last_click: Option<(Id, usize, Instant)>,
    /// Icône glissée dessinée au-dessus des fenêtres (MLG-515).
    pub(in crate::ui) ghost: Option<ghost::Ghost>,
    /// Éléments glissés hors de HyprFiles, dessinés par le bureau (MLG-515).
    pub(in crate::ui) files_ghost: Option<ghost::FilesGhost>,
    /// Surface survolée par un glisser-déposer de fichiers, et fichiers déjà
    /// posés pendant ce dépôt (pour les ranger côte à côte).
    pub(in crate::ui) drop_hover: Option<Id>,
    pub(in crate::ui) drop_count: u16,
    /// Dossier Bureau suivi (réglage `desktop_files`) : empreinte, dernier
    /// relevé.
    stamp: Option<(crate::desktop_files::Stamp, Instant)>,
}

impl State {
    /// Un geste du bureau suit le pointeur : voir `App::tracks_pointer`.
    pub(in crate::ui) fn tracks_pointer(&self) -> bool {
        self.drag.is_some() || self.lasso.is_some()
    }
}

#[derive(Debug)]
pub(in crate::ui) struct Drag {
    pub(in crate::ui) win: Id,
    pub(in crate::ui) icon: usize,
    pub(in crate::ui) start: Point,
    pub(in crate::ui) active: bool,
    /// Appui simple dans une sélection de plusieurs icônes : elle reste
    /// entière pour être glissée, et se réduit à l'icône si l'on relâche
    /// sans avoir glissé (règle de HyprFiles, MLG-511).
    pub(in crate::ui) collapse: bool,
    /// Ctrl ou Maj tenus à l'appui : le relâchement n'ouvre rien.
    pub(in crate::ui) modified: bool,
}

/// Messages du bureau.
#[derive(Debug, Clone)]
pub enum DMsg {
    /// Appui gauche sur une icône (surface, icône).
    IconPress(Id, usize),
    /// Clic droit sur une icône.
    IconContext(Id, usize),
    /// Icône survolée, ou plus aucune.
    IconHover(Option<(Id, usize)>),
    /// Appui gauche sur le fond : lasso, ou clic qui vide la sélection
    /// (MLG-511).
    Press(Id),
    /// Clic droit sur le fond.
    Context(Id),
    /// Dépôt venu de HyprFiles (MLG-515) : pointeur et fenêtres relevés,
    /// la réponse peut partir.
    DropAt {
        paths: Vec<PathBuf>,
        at: Option<(f32, f32)>,
        clients: Arc<serde_json::Value>,
    },
    /// Icônes lâchées : la fenêtre sous le pointeur (classe, titre), s'il y
    /// en a une (MLG-515).
    IconDropAt {
        win: Id,
        icon: usize,
        at: Point,
        window: Option<(String, String)>,
        keys: hyprdesk_files::transfer::Keys,
    },
    /// Trame du fantôme de HyprFiles : pointeur à redemander (MLG-515).
    GhostTick,
    /// Pointeur relevé pour le fantôme de HyprFiles (global).
    GhostAt(Option<(f32, f32)>),
    /// Image de l'élément glissé hors de HyprFiles : chemin glissé, image,
    /// extension en pastille.
    GhostImage(PathBuf, Option<PathBuf>, Option<String>),
}

impl App {
    pub(in crate::ui) fn desk_update(&mut self, msg: DMsg) -> Task<Msg> {
        match msg {
            DMsg::IconPress(win, icon) => {
                self.icon_press(win, icon);
                Task::none()
            }
            DMsg::IconContext(win, idx) => {
                self.desk.drag = None;
                // HyprFiles : clic droit hors de la sélection, l'icône seule ;
                // dans la sélection, elle reste entière.
                if self.is_picked(win, idx) {
                    self.desk.selected = Some((win, idx));
                } else {
                    self.pick(win, idx, false, false);
                }
                self.open_icon_menu(win, idx)
            }
            DMsg::IconHover(h) => {
                if let Some((id, index)) = self.desk.hovered {
                    let _ = self.update_inner(Msg::Hover(format!("desktop:{id:?}:{index}"), false));
                }
                self.desk.hovered = h;
                if let Some((id, index)) = h {
                    return self.update_inner(Msg::Hover(format!("desktop:{id:?}:{index}"), true));
                }
                Task::none()
            }
            DMsg::Press(win) => {
                self.desk_press(win);
                Task::none()
            }
            DMsg::Context(win) => {
                self.desk.drag = None;
                self.desk.lasso = None;
                self.open_desk_menu(win)
            }
            DMsg::DropAt { paths, at, clients } => self.desk_drop_at(paths, at, &clients),
            DMsg::IconDropAt {
                win,
                icon,
                at,
                window,
                keys,
            } => self.icon_drop_at(win, icon, at, window, keys),
            DMsg::GhostTick => self.files_ghost_tick(),
            DMsg::GhostAt(at) => self.files_ghost_at(at),
            DMsg::GhostImage(path, image, badge) => {
                self.files_ghost_image(path, image, badge);
                Task::none()
            }
        }
    }

    /// Appui sur une icône. Règle de HyprFiles (MLG-511) : Ctrl bascule, Maj
    /// étend ; un appui simple dans une sélection de plusieurs la garde pour
    /// la glisser.
    fn icon_press(&mut self, win: Id, icon: usize) {
        let start = self.cursor.get(&win).copied().unwrap_or(Point::ORIGIN);
        let (ctrl, shift) = (self.mods.control(), self.mods.shift());
        let same = self.desk.selected.is_some_and(|(w, _)| w == win);
        let collapse = same
            && hyprdesk_files::selection::keeps_for_drag(&self.desk.picked, &icon, !ctrl && !shift);
        self.desk.lasso = None;
        if collapse {
            self.desk.selected = Some((win, icon));
        } else {
            self.pick(win, icon, shift, ctrl);
        }
        // Une icône que Ctrl vient de retirer ne se glisse pas.
        self.desk.drag = self.desk.picked.contains(&icon).then_some(Drag {
            win,
            icon,
            start,
            active: false,
            collapse,
            modified: ctrl || shift,
        });
    }

    /// Le pointeur a bougé sur `win` : lasso, ou icône qui part.
    pub(in crate::ui) fn desk_cursor(&mut self, win: Id, p: Point) -> Task<Msg> {
        if self.desk_lasso_move(win, p) {
            return Task::none();
        }
        if let Some(d) = self.desk.drag.as_mut()
            && d.win == win
            && !d.active
            && p.distance(d.start) > DRAG_THRESHOLD
        {
            d.active = true;
            // Au-dessus des fenêtres, l'icône reste visible jusqu'à
            // HyprFiles (MLG-515).
            return self.ghost_open(win);
        }
        Task::none()
    }

    /// Bouton relâché, et aucun autre geste ne l'attendait.
    pub(in crate::ui) fn desk_released(&mut self) -> Task<Msg> {
        if self.desk_lasso_release() {
            return Task::none();
        }
        match self.desk.drag.take() {
            // Sur une fenêtre HyprFiles, les fichiers lui vont (MLG-515).
            Some(d) if d.active => self.icon_release(d.win, d.icon),
            // Ctrl ou Maj : le clic choisit, il n'ouvre rien.
            Some(d) if d.modified => {
                self.desk.last_click = None;
                Task::none()
            }
            // Comme sur un bureau classique : un clic sélectionne, un
            // double clic ouvre (ou un clic, selon `icon_double_click`).
            Some(d) => {
                if d.collapse {
                    self.pick(d.win, d.icon, false, false);
                }
                let now = Instant::now();
                let double = self.desk.last_click.is_some_and(|(w, i, at)| {
                    w == d.win && i == d.icon && now.duration_since(at) < DOUBLE_CLICK
                });
                if !self.cfg.general.icon_double_click || double {
                    self.desk.last_click = None;
                    self.launch_from(Some(d.win), d.icon)
                } else {
                    self.desk.last_click = Some((d.win, d.icon, now));
                    Task::none()
                }
            }
            // Clic ailleurs que sur une icône : plus de sélection.
            None => {
                self.clear_selection();
                Task::none()
            }
        }
    }

    /// Dossier Bureau en icônes : a-t-il changé depuis le dernier relevé ?
    pub(in crate::ui) fn desk_folder_changed(&mut self, now: Instant) -> bool {
        if !self.cfg.general.desktop_files
            || self
                .desk
                .stamp
                .is_some_and(|(_, at)| now.duration_since(at) < FOLDER_EVERY)
        {
            return false;
        }
        let s = crate::desktop_files::stamp();
        let changed = self.desk.stamp.is_some_and(|(old, _)| old != s);
        self.desk.stamp = Some((s, now));
        changed
    }
}
