//! Zoom des vues et des images (voir `crate::zoom`).

use super::*;
use crate::zoom::{Magnifier, Scale};

/// Ce qu'une vue garde en place quand ses éléments changent de taille : un
/// élément, et sa distance au haut de la vue.
struct Kept {
    slot: usize,
    index: usize,
    from_top: f32,
}

impl App {
    /// Zoom de la vue du panneau `pane`, l'actif par défaut : celui sous le
    /// pointeur pour la molette.
    pub(super) fn zoom_view(
        &mut self,
        id: window::Id,
        browser: &mut Browser,
        pane: Option<usize>,
        zoom: Zoom,
    ) -> Task<Message> {
        let pane = pane
            .filter(|pane| *pane < browser.panes.len())
            .unwrap_or(browser.active);
        let remembers = self.remembers(browser);
        let tab = browser.panes[pane].tab_mut();
        let before = self.sizes(tab);
        let (mut icon, mut row) = before;
        let scale = Scale::of(tab.mode);
        match scale {
            Scale::Picture => {
                if !tab.magnifies() {
                    return Task::none();
                }
                return magnify(&mut tab.magnifier, Magnify::Zoom(zoom));
            }
            Scale::Icon => icon = scale.apply(icon, zoom, &mut browser.wheel),
            Scale::Row => row = scale.apply(row, zoom, &mut browser.wheel),
        }
        if !remembers {
            return self.resize_views(id, browser, icon, row);
        }
        // La taille d'origine rend le dossier aux Réglages.
        let own = |value: f32| (zoom != Zoom::Reset).then_some(value);
        if scale == Scale::Icon {
            tab.icon_size = own(icon);
        } else {
            tab.row_size = own(row);
        }
        let (icon, row) = (tab.icon_size, tab.row_size);
        let resize = self.resize_tab(id, tab, before);
        let keep = self.keep_tab_view(id, true, browser.panes[pane].tab(), |view| {
            (view.icon_size, view.row_size) = (icon, row);
        });
        Task::batch([resize, keep])
    }

    /// Nouvelle taille des icônes (grille) et des lignes (liste), dans toutes
    /// les fenêtres : ce qu'on regardait reste en place.
    pub(super) fn resize_views(
        &mut self,
        id: window::Id,
        browser: &mut Browser,
        icon: f32,
        row: f32,
    ) -> Task<Message> {
        let before = (self.settings.icon_size, self.settings.row_size);
        if before == (icon, row) {
            return Task::none();
        }
        (self.settings.icon_size, self.settings.row_size) = (icon, row);
        let mut tasks = vec![self.resize_window(id, browser, before)];
        let others: Vec<_> = self.browsers.keys().copied().filter(|o| *o != id).collect();
        for other in others {
            tasks.push(self.with_browser(other, |app, browser| {
                app.resize_window(other, browser, before)
            }));
        }
        tasks.push(self.save_settings(id));
        Task::batch(tasks)
    }

    fn resize_window(
        &mut self,
        id: window::Id,
        browser: &mut Browser,
        before: (f32, f32),
    ) -> Task<Message> {
        let mut tasks = Vec::new();
        for pane in &mut browser.panes {
            let tab = pane.tab_mut();
            let before = tab.sizes(before);
            tasks.push(self.resize_tab(id, tab, before));
        }
        Task::batch(tasks)
    }

    /// Les tailles de l'onglet ont changé depuis `before`.
    fn resize_tab(&mut self, id: window::Id, tab: &mut Tab, before: (f32, f32)) -> Task<Message> {
        let after = self.sizes(tab);
        if after == before {
            return Task::none();
        }
        let mut tasks = Vec::new();
        for kept in self.kept(tab, before) {
            tasks.push(self.put_back(tab, &kept, after));
        }
        tab.thumbnail_range = 0..0;
        tasks.push(self.update_thumbnails(id, tab));
        Task::batch(tasks)
    }

    /// Éléments par ligne et pas des lignes d'une vue, à ces tailles.
    fn rows(&self, mode: Mode, width: f32, (icon, row): (f32, f32)) -> (usize, f32) {
        let text = self.design.typography.body_size;
        if mode == Mode::Icons {
            (grid_columns(width, icon), grid_pitch(icon, text))
        } else {
            (1, list_pitch(row, text))
        }
    }

    /// L'élément choisi s'il est à l'écran, sinon le premier visible.
    fn kept(&self, tab: &Tab, sizes: (f32, f32)) -> Vec<Kept> {
        if tab.mode == Mode::Gallery {
            return Vec::new();
        }
        tab.slots
            .iter()
            .enumerate()
            .filter(|(_, slot)| !slot.entries.is_empty())
            .map(|(number, slot)| {
                let view = &slot.scroll;
                let (columns, pitch) = self.rows(tab.mode, view.width, sizes);
                let top = |index: usize| (index / columns) as f32 * pitch - view.offset;
                let index = slot
                    .cursor
                    .filter(|index| {
                        let top = top(*index);
                        top + pitch > 0. && top < view.height
                    })
                    .unwrap_or_else(|| {
                        let row = (view.offset / pitch).round().max(0.) as usize;
                        (row * columns).min(slot.entries.len() - 1)
                    });
                Kept {
                    slot: number,
                    index,
                    from_top: top(index),
                }
            })
            .collect()
    }

    fn put_back(&self, tab: &mut Tab, kept: &Kept, sizes: (f32, f32)) -> Task<Message> {
        let mode = tab.mode;
        let id = tab.id;
        let slot = &mut tab.slots[kept.slot];
        let view = &slot.scroll;
        let (columns, pitch) = self.rows(mode, view.width, sizes);
        let total = slot.entries.len().div_ceil(columns) as f32 * pitch;
        let margin = if mode == Mode::Icons {
            GRID_PADDING.1
        } else {
            LIST_PADDING.1
        };
        let top = (kept.index / columns) as f32 * pitch;
        // Entier à l'écran, même si la ligne a grandi au bas de la vue.
        let from_top = kept
            .from_top
            .min(view.height - pitch)
            .max(kept.from_top.min(0.));
        let y = (top - from_top)
            .min(total + 2. * margin - view.height)
            .max(0.);
        slot.scroll.offset = y;
        scroll_vertical(scroll_id(id, kept.slot, slot.generation), y)
    }
}

/// Agrandit l'image, ou la déplace.
pub(super) fn magnify(look: &mut Magnifier, action: Magnify) -> Task<Message> {
    match action {
        Magnify::Zoom(zoom) => {
            if let Some(at) = look.zoom(zoom) {
                return operation::snap_to(look.scroll.clone(), at);
            }
        }
        Magnify::Grab => look.grab(),
        Magnify::Release => look.release(),
        Magnify::Move(to) => {
            if let Some((x, y)) = look.moved(to) {
                return operation::scroll_by(look.scroll.clone(), AbsoluteOffset { x, y });
            }
        }
        Magnify::Scrolled(view) => look.scrolled(view),
    }
    Task::none()
}
