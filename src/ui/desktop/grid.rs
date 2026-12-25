//! Grille des icônes du bureau : cases, clavier, Coup d'œil.

use std::path::PathBuf;

use iced::window::Id;
use iced::{Task, keyboard};

use crate::config::{self, IconDef};
use crate::layout::{self, Cell};
use crate::ui::{App, Msg, index_of};

impl App {
    /// Icônes d'une surface avec leur cellule : (index dans cfg.icons, cellule).
    pub(in crate::ui) fn placed(&self, id: Id) -> Vec<(usize, Cell)> {
        let Some((m, d)) = self.desktop_of(id) else {
            return Vec::new();
        };
        let g = &self.cfg.general.grid;
        let size = self.size_of(id);
        let (cols, rows) = layout::grid_dims(size.width, size.height, g.cell, g.gap, g.margin);
        let wanted: Vec<Option<Cell>> = d
            .icons
            .iter()
            .map(|i| {
                self.layout
                    .get(&layout::key(&m.name, &m.workspace, &i.id))
                    .or(i.pos)
            })
            .collect();
        let cells = layout::place(&wanted, cols, rows);
        d.icons
            .iter()
            .zip(cells)
            .filter_map(|(i, c)| Some((index_of(&self.cfg.icons, *i), c?)))
            .collect()
    }

    /// Icône du bureau sélectionnée (clic ou flèches) quand c'est un fichier
    /// ou un dossier : la cible de « Mettre à la corbeille » du menu
    /// « hyprdesk » (HIG MENU-04).
    pub(in crate::ui) fn selected_file(&self) -> Option<&IconDef> {
        let (_, idx) = self.desk.selected?;
        self.cfg
            .icons
            .get(idx)
            .filter(|d| matches!(d.kind, crate::config::IconKind::Path(_)))
    }

    /// Coup d'œil (MLG-362) sur l'icône `icon` d'un fichier du bureau `id`
    /// (touche Espace, menu du clic droit) : les fichiers du même bureau, dans
    /// l'ordre de la grille, en voisins. Une icône qui n'est pas un fichier : rien.
    pub(in crate::ui) fn desktop_quicklook(&mut self, id: Id, icon: usize) -> Task<Msg> {
        let mut files: Vec<(Cell, usize)> = self.placed(id).iter().map(|(i, c)| (*c, *i)).collect();
        files.sort();
        let mut paths: Vec<(usize, PathBuf)> = files
            .into_iter()
            .filter_map(|(_, i)| match &self.cfg.icons.get(i)?.kind {
                config::IconKind::Path(p) => Some((i, p.clone())),
                _ => None,
            })
            .collect();
        let at = match paths.iter().position(|(k, _)| *k == icon) {
            Some(at) => at,
            // Icône hors de la grille de ce bureau : elle seule.
            None => match self.cfg.icons.get(icon).map(|d| &d.kind) {
                Some(config::IconKind::Path(p)) => {
                    paths = vec![(icon, p.clone())];
                    0
                }
                _ => return Task::none(),
            },
        };
        self.quicklook_open(
            paths.into_iter().map(|(_, p)| p).collect(),
            at,
            crate::portal_fenetre::Ancre::Écran,
        )
    }

    pub(in crate::ui) fn navigate(&mut self, id: Id, key: &keyboard::Key) -> Task<Msg> {
        use keyboard::key::Named;
        let placed = self.placed(id);
        if placed.is_empty() {
            return Task::none();
        }
        let cur = self
            .desk
            .selected
            .filter(|(w, _)| *w == id)
            .and_then(|(_, i)| placed.iter().find(|(x, _)| *x == i).copied());
        let pick = |pred: &dyn Fn(Cell) -> Option<u32>| {
            placed
                .iter()
                .filter_map(|(i, c)| pred(*c).map(|k| (k, *i)))
                .min()
                .map(|(_, i)| i)
        };
        // Ctrl+A : toutes les icônes, comme dans HyprFiles (MLG-511).
        if self.mods.control()
            && matches!(key.as_ref(), keyboard::Key::Character(c) if c.eq_ignore_ascii_case("a"))
        {
            self.pick_all(id);
            return Task::none();
        }
        let next = match (key, cur) {
            // Entrée ouvre toutes les icônes choisies (HyprFiles : « Ouvrir »).
            (keyboard::Key::Named(Named::Enter), Some((i, _))) => {
                let mut picked = self.picked_icons(id);
                if picked.is_empty() {
                    picked.push(i);
                }
                return Task::batch(
                    picked
                        .into_iter()
                        .map(|icon| self.launch_from(Some(id), icon))
                        .collect::<Vec<_>>(),
                );
            }
            // Coup d'œil (MLG-362) sur l'icône choisie d'un fichier ; les
            // flèches de la carte passent aux autres fichiers du bureau.
            (keyboard::Key::Named(Named::Space), Some((i, _))) => {
                return self.desktop_quicklook(id, i);
            }
            (keyboard::Key::Named(Named::Space), None) => return Task::none(),
            (keyboard::Key::Named(Named::Enter), None) => None,
            (_, None) => placed
                .iter()
                .min_by_key(|(_, c)| (c.0, c.1))
                .map(|(i, _)| *i),
            (keyboard::Key::Named(n), Some((_, (c, r)))) => {
                let dist = |a: u16, b: u16| (a as i32 - b as i32).unsigned_abs();
                match n {
                    Named::ArrowDown => pick(&|(cc, rr)| (cc == c && rr > r).then(|| dist(rr, r))),
                    Named::ArrowUp => pick(&|(cc, rr)| (cc == c && rr < r).then(|| dist(rr, r))),
                    Named::ArrowRight => {
                        pick(&|(cc, rr)| (cc > c).then(|| dist(cc, c) * 1000 + dist(rr, r)))
                    }
                    Named::ArrowLeft => {
                        pick(&|(cc, rr)| (cc < c).then(|| dist(cc, c) * 1000 + dist(rr, r)))
                    }
                    _ => return Task::none(),
                }
            }
            _ => return Task::none(),
        };
        // Maj+flèche étend la sélection depuis l'ancre (HyprFiles).
        if let Some(i) = next {
            self.pick(id, i, self.mods.shift(), false);
        }
        Task::none()
    }
}
