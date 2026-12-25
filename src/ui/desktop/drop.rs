//! Dépôts sur le bureau : fichiers venus d'ailleurs, icônes déplacées.

use std::collections::HashSet;

use iced::Task;
use iced::window::Id;

use crate::layout;
use crate::ui::{App, DropEvent, Msg};

impl App {
    /// Glisser-déposer de fichiers vers le bureau : chaque fichier ou dossier
    /// devient une icône, posée dans la case sous le pointeur (puis les
    /// suivantes pour un dépôt de plusieurs fichiers).
    pub(in crate::ui) fn on_drop(&mut self, win: Id, ev: DropEvent) -> Task<Msg> {
        // Le dock reçoit les siens : une application à épingler (HIG DAT-04).
        if self.launcher_surfaces.contains_key(&win) {
            return self.dock_drop_event(win, ev);
        }
        match ev {
            DropEvent::Hover(_) => {
                self.desk.drop_hover = Some(win);
                self.desk.drop_count = 0;
                Task::none()
            }
            DropEvent::Left => {
                self.desk.drop_hover = None;
                Task::none()
            }
            DropEvent::File(path) => {
                // Seulement sur le bureau (pas la barre, le lanceur, les tiroirs).
                if !self.surfaces.contains_key(&win) || !self.cfg.plugin_on("icons") {
                    return Task::none();
                }
                let sel = self
                    .monitor(win)
                    .map(|m| self.cfg.general.icon_scope.selector(&m.name, &m.workspace))
                    .unwrap_or_default();
                let Some(id) = self.settings.add_dropped(&path, sel) else {
                    return Task::none();
                };
                tracing::info!(
                    "{}",
                    crate::tr!("icône déposée : {path}", path = path.display())
                );
                if let Some(cell) = self.drop_cell(win, self.desk.drop_count)
                    && let Some(m) = self.monitor(win).cloned()
                {
                    self.layout
                        .set(layout::key(&m.name, &m.workspace, &id), cell);
                    self.layout.save();
                }
                self.desk.drop_count += 1;
                self.desk.drop_hover = None;
                self.commit()
            }
        }
    }

    /// Case libre sous le pointeur (ou la `n`-ième suivante sur la ligne).
    pub(in crate::ui) fn drop_cell(&self, win: Id, n: u16) -> Option<(u16, u16)> {
        let p = self.cursor.get(&win).copied()?;
        let g = self.cfg.general.grid.clone();
        let size = self.size_of(win);
        let (cols, rows) = layout::grid_dims(size.width, size.height, g.cell, g.gap, g.margin);
        let (rl, rt, _, _) = self.reserved(win);
        let (c, r) = layout::cell_at(p.x - rl, p.y - rt, g.cell, g.gap, g.margin, cols, rows)?;
        let taken: Vec<(u16, u16)> = self.placed(win).into_iter().map(|(_, c)| c).collect();
        // Case visée, puis les suivantes (ligne par ligne) jusqu'à une libre.
        (0..cols as u32 * rows as u32)
            .map(|k| {
                let i = (r as u32 * cols as u32 + c as u32 + k) % (cols as u32 * rows as u32);
                ((i % cols as u32) as u16, (i / cols as u32) as u16)
            })
            .filter(|cell| !taken.contains(cell))
            .nth(n as usize)
    }

    pub(in crate::ui) fn drop_icon(&mut self, win: Id, icon: usize) {
        let moving = self.moving_icons(win, icon);
        if moving.len() > 1 {
            return self.drop_icons(win, icon, &moving);
        }
        let Some(p) = self.cursor.get(&win).copied() else {
            return;
        };
        let g = self.cfg.general.grid.clone();
        let size = self.size_of(win);
        let (cols, rows) = layout::grid_dims(size.width, size.height, g.cell, g.gap, g.margin);
        // Le curseur est en coordonnées de surface ; la grille commence après la zone réservée.
        let (rl, rt, _, _) = self.reserved(win);
        let Some(target) = layout::cell_at(p.x - rl, p.y - rt, g.cell, g.gap, g.margin, cols, rows)
        else {
            return;
        };
        let placed = self.placed(win);
        let Some(&(_, from)) = placed.iter().find(|(i, _)| *i == icon) else {
            return;
        };
        let Some(m) = self.monitor(win).cloned() else {
            return;
        };
        let key_of = |i: usize| layout::key(&m.name, &m.workspace, &self.cfg.icons[i].id);
        // Cellule occupée : les deux icônes échangent leur place.
        if let Some(&(other, _)) = placed.iter().find(|(_, c)| *c == target) {
            let k = key_of(other);
            self.layout.set(k, from);
        }
        let k = key_of(icon);
        self.layout.set(k, target);
        self.layout.save();
    }

    /// Plusieurs icônes lâchées ensemble (MLG-511) : chacune garde son écart
    /// à l'icône glissée, qui tombe sous le pointeur ; une case hors de la
    /// grille ou prise par une icône restée en place cède la place à la case
    /// libre la plus proche.
    pub(in crate::ui) fn drop_icons(&mut self, win: Id, icon: usize, moving: &[usize]) {
        let Some(p) = self.cursor.get(&win).copied() else {
            return;
        };
        let g = self.cfg.general.grid.clone();
        let size = self.size_of(win);
        let (cols, rows) = layout::grid_dims(size.width, size.height, g.cell, g.gap, g.margin);
        let (rl, rt, _, _) = self.reserved(win);
        let Some(target) = layout::cell_at(p.x - rl, p.y - rt, g.cell, g.gap, g.margin, cols, rows)
        else {
            return;
        };
        let placed = self.placed(win);
        let from = |i: usize| placed.iter().find(|(x, _)| *x == i).map(|(_, c)| *c);
        let Some(origin) = from(icon) else {
            return;
        };
        let Some(m) = self.monitor(win).cloned() else {
            return;
        };
        let (dc, dr) = (
            target.0 as i32 - origin.0 as i32,
            target.1 as i32 - origin.1 as i32,
        );
        let (cols, rows) = (cols as i32, rows as i32);
        let mut taken: HashSet<(u16, u16)> = placed
            .iter()
            .filter(|(i, _)| !moving.contains(i))
            .map(|(_, c)| *c)
            .collect();
        let order = std::iter::once(icon).chain(moving.iter().copied().filter(|&i| i != icon));
        for i in order {
            let Some((c, r)) = from(i) else {
                continue;
            };
            let want = (
                (c as i32 + dc).clamp(0, cols - 1),
                (r as i32 + dr).clamp(0, rows - 1),
            );
            let free = |cell: &(i32, i32)| !taken.contains(&(cell.0 as u16, cell.1 as u16));
            let cell = if free(&want) {
                Some(want)
            } else {
                (0..cols)
                    .flat_map(|c| (0..rows).map(move |r| (c, r)))
                    .filter(free)
                    .min_by_key(|&(c, r)| ((c - want.0).abs() + (r - want.1).abs(), c, r))
            };
            let Some((c, r)) = cell else {
                continue;
            };
            let cell = (c as u16, r as u16);
            taken.insert(cell);
            self.layout.set(
                layout::key(&m.name, &m.workspace, &self.cfg.icons[i].id),
                cell,
            );
        }
        self.layout.save();
    }
}
