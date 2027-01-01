//! Sélection des icônes du bureau (MLG-511) : la règle de HyprFiles, tirée
//! de la crate commune `hyprdesk-files` — clic, Ctrl+clic, Maj+clic, Ctrl+A,
//! lasso tracé depuis le fond, Échap.
//!
//! `State::selected` reste l'icône courante (celle des flèches, d'Entrée,
//! d'Espace et du menu) ; `State::picked` tient les icônes choisies sur la
//! même surface. L'ordre des icônes, pour Maj+clic, est celui de la grille :
//! colonne par colonne, de haut en bas, comme le placement automatique.

use std::collections::HashSet;

use iced::widget::{container, pin};
use iced::window::Id;
use iced::{Border, Element, Point, Rectangle};

use hyprdesk_files::selection;

use crate::ui::{App, Msg, color};

/// Lasso tracé sur le fond du bureau, en coordonnées de la surface.
#[derive(Debug)]
pub(in crate::ui) struct DeskLasso {
    pub win: Id,
    pub start: Point,
    pub at: Point,
    /// Le pointeur a assez bougé : c'est un lasso, plus un clic.
    pub active: bool,
    /// Sélection d'avant (Ctrl ou Maj tenus à l'appui : on y ajoute).
    pub base: HashSet<usize>,
}

impl DeskLasso {
    fn area(&self) -> Rectangle {
        Rectangle {
            x: self.start.x.min(self.at.x),
            y: self.start.y.min(self.at.y),
            width: (self.start.x - self.at.x).abs(),
            height: (self.start.y - self.at.y).abs(),
        }
    }
}

impl App {
    /// Plus rien de choisi.
    pub(in crate::ui) fn clear_selection(&mut self) {
        self.desk.selected = None;
        self.desk.picked.clear();
        self.desk.anchor = None;
        self.desk.lasso = None;
    }

    /// Icônes de la surface dans l'ordre de la grille.
    pub(in crate::ui) fn grid_order(&self, win: Id) -> Vec<usize> {
        let mut placed = self.placed(win);
        placed.sort_by_key(|(_, (c, r))| (*c, *r));
        placed.into_iter().map(|(i, _)| i).collect()
    }

    /// L'icône est choisie (et donc mise en évidence).
    pub(in crate::ui) fn is_picked(&self, win: Id, icon: usize) -> bool {
        self.desk.selected.is_some_and(|(w, _)| w == win) && self.desk.picked.contains(&icon)
    }

    /// Icônes choisies de la surface, dans l'ordre de la grille.
    pub(in crate::ui) fn picked_icons(&self, win: Id) -> Vec<usize> {
        if self.desk.selected.is_none_or(|(w, _)| w != win) {
            return Vec::new();
        }
        self.grid_order(win)
            .into_iter()
            .filter(|i| self.desk.picked.contains(i))
            .collect()
    }

    /// Icônes qui partent avec `icon` glissée : toute la sélection si elle
    /// en fait partie, sinon elle seule.
    pub(in crate::ui) fn moving_icons(&self, win: Id, icon: usize) -> Vec<usize> {
        if self.is_picked(win, icon) && self.desk.picked.len() > 1 {
            self.picked_icons(win)
        } else {
            vec![icon]
        }
    }

    /// Clic sur une icône : `extend` pour Maj, `toggle` pour Ctrl.
    pub(in crate::ui) fn pick(&mut self, win: Id, icon: usize, extend: bool, toggle: bool) {
        if self.desk.selected.is_none_or(|(w, _)| w != win) {
            self.desk.picked.clear();
            self.desk.anchor = None;
        }
        let items = self.grid_order(win);
        let Some(index) = items.iter().position(|&i| i == icon) else {
            return;
        };
        // L'ancre est gardée par icône : une icône déplacée reste l'ancre.
        let mut anchor = self
            .desk
            .anchor
            .and_then(|a| items.iter().position(|&i| i == a));
        selection::click(
            &items,
            |i| *i,
            index,
            extend,
            toggle,
            &mut self.desk.picked,
            &mut anchor,
        );
        self.desk.anchor = anchor.map(|rank| items[rank]);
        self.desk.selected = Some((win, icon));
    }

    /// Ctrl+A : toutes les icônes de la surface.
    pub(in crate::ui) fn pick_all(&mut self, win: Id) {
        let items = self.grid_order(win);
        let Some(&first) = items.first() else {
            return;
        };
        if self.desk.selected.is_none_or(|(w, _)| w != win) {
            self.desk.selected = Some((win, first));
        }
        self.desk.picked = items.into_iter().collect();
    }

    /// Appui sur le fond du bureau : début d'un lasso (ou d'un clic qui
    /// vide la sélection).
    pub(in crate::ui) fn desk_press(&mut self, win: Id) {
        let start = self.cursor.get(&win).copied().unwrap_or(Point::ORIGIN);
        let add = self.mods.control() || self.mods.shift();
        let base = if add && self.desk.selected.is_some_and(|(w, _)| w == win) {
            self.desk.picked.clone()
        } else {
            HashSet::new()
        };
        self.desk.drag = None;
        self.desk.lasso = Some(DeskLasso {
            win,
            start,
            at: start,
            active: false,
            base,
        });
    }

    /// Le pointeur bouge pendant un lasso : les icônes couvertes rejoignent
    /// la sélection. `true` si le lasso a pris ce mouvement.
    pub(in crate::ui) fn desk_lasso_move(&mut self, win: Id, p: Point) -> bool {
        let Some(lasso) = self.desk.lasso.as_mut().filter(|l| l.win == win) else {
            return false;
        };
        lasso.at = p;
        if !lasso.active && p.distance(lasso.start) > crate::ui::DRAG_THRESHOLD {
            lasso.active = true;
        }
        if !lasso.active {
            return true;
        }
        let area = lasso.area();
        let base = lasso.base.clone();
        let hits = self.lasso_hits(win, area);
        self.desk.picked = selection::lasso(Some(&base), hits.iter().copied());
        self.desk.anchor = hits.first().copied();
        self.desk.selected = hits
            .last()
            .copied()
            .or_else(|| self.grid_order(win).into_iter().find(|i| base.contains(i)))
            .map(|i| (win, i));
        true
    }

    /// Relâchement : un lasso qui n'a pas bougé est un clic sur le fond, qui
    /// vide la sélection. `true` si un lasso était en cours.
    pub(in crate::ui) fn desk_lasso_release(&mut self) -> bool {
        let Some(lasso) = self.desk.lasso.take() else {
            return false;
        };
        if !lasso.active {
            self.clear_selection();
        }
        true
    }

    /// Icônes dont la case touche `area` (coordonnées de la surface).
    fn lasso_hits(&self, win: Id, area: Rectangle) -> Vec<usize> {
        let g = &self.cfg.general.grid;
        let step = (g.cell + g.gap) as f32;
        let (rl, rt, _, _) = self.reserved(win);
        let mut hits: Vec<(u16, u16, usize)> = self
            .placed(win)
            .into_iter()
            .filter(|(_, (c, r))| {
                let cell = Rectangle {
                    x: rl + g.margin as f32 + *c as f32 * step,
                    y: rt + g.margin as f32 + *r as f32 * step,
                    width: g.cell as f32,
                    height: g.cell as f32,
                };
                cell.intersects(&area)
            })
            .map(|(i, (c, r))| (c, r, i))
            .collect();
        hits.sort();
        hits.into_iter().map(|(_, _, i)| i).collect()
    }

    /// Rectangle du lasso, à poser dans la couche des icônes (décalée de la
    /// zone réservée).
    pub(in crate::ui) fn view_desk_lasso(&self, win: Id) -> Option<Element<'_, Msg>> {
        let lasso = self
            .desk
            .lasso
            .as_ref()
            .filter(|l| l.win == win && l.active)?;
        let area = lasso.area();
        let (rl, rt, _, _) = self.reserved(win);
        let accent = self.cfg.general.theme.accent;
        Some(
            pin(container(iced::widget::Space::new())
                .width(area.width)
                .height(area.height)
                .style(move |_| container::Style {
                    background: Some(color(accent, 0.16).into()),
                    border: Border::default()
                        .rounded(4)
                        .width(1.0)
                        .color(color(accent, 0.75)),
                    ..Default::default()
                }))
            .x(area.x - rl)
            .y(area.y - rt)
            .into(),
        )
    }
}

#[cfg(test)]
pub(in crate::ui) mod tests {
    use std::path::PathBuf;
    use std::sync::Arc;

    use iced::window::Id;
    use iced::{Point, Size};

    use crate::config::{Config, IconDef, IconKind, Origin, Selector};
    use crate::hypr::Monitor;
    use crate::ui::desktop::DMsg;
    use crate::ui::{App, DesktopMode, Msg};

    /// Bureau relevé de 1280×720, sans zone réservée, et ses icônes aux
    /// cases données. Grille par défaut : cases de 96, pas de 112, marge
    /// de 32.
    pub(in crate::ui) fn desk(cells: &[(u16, u16)]) -> (App, Id) {
        // Un écran par essai : la disposition enregistrée par l'un (dossier
        // d'état commun au processus) ne doit pas placer les icônes d'un autre.
        static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let screen = format!(
            "ESSAI-SELECTION-{}",
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        );
        let (mut app, _) = App::boot_with(PathBuf::from("/tmp/hyprdesk-ui-test/config.lua"), true);
        let win = Id::unique();
        app.monitors = vec![Monitor {
            dpms_off: false,
            name: screen.clone(),
            width: 1280,
            height: 720,
            workspace: "1".into(),
            base: String::new(),
            focused: true,
            reserved: (0.0, 0.0, 0.0, 0.0),
            universe: None,
            x: 0.0,
            y: 0.0,
            scale: 1.0,
        }];
        app.surfaces.insert(win, screen.clone());
        app.sizes.insert(win, Size::new(1280.0, 720.0));
        app.raised.insert(win);
        app.ws_modes.insert("1".into(), DesktopMode::FullDesktop);
        app.applied
            .insert(screen, (DesktopMode::FullDesktop, "1".into()));
        let mut cfg = Config::default();
        for (i, &(c, r)) in cells.iter().enumerate() {
            cfg.icons.push(IconDef {
                origin: Origin::User,
                sel: Selector::default(),
                id: format!("essai-{i}"),
                label: Some(format!("Fichier {i}")),
                kind: IconKind::Path(format!("/tmp/essai-{i}").into()),
                icon: None,
                pos: Some((c, r)),
            });
        }
        app.cfg = Arc::new(cfg);
        (app, win)
    }

    /// Centre de la case (c, r), en coordonnées de la surface.
    pub(in crate::ui) fn center(c: u16, r: u16) -> Point {
        Point::new(80.0 + 112.0 * c as f32, 80.0 + 112.0 * r as f32)
    }

    fn picked(app: &App, win: Id) -> Vec<usize> {
        app.picked_icons(win)
    }

    fn cell_of(app: &App, win: Id, icon: usize) -> (u16, u16) {
        app.placed(win)
            .into_iter()
            .find(|(i, _)| *i == icon)
            .map(|(_, c)| c)
            .expect("icône posée")
    }

    #[test]
    fn clic_ctrl_maj_et_tout_comme_hyprfiles() {
        // Ordre de la grille : colonne 0 de haut en bas, puis colonne 1.
        let (mut app, win) = desk(&[(1, 0), (0, 0), (0, 2), (0, 1)]);
        assert_eq!(app.grid_order(win), vec![1, 3, 2, 0]);
        app.pick(win, 1, false, false);
        assert_eq!(picked(&app, win), vec![1]);
        app.pick(win, 2, false, true);
        assert_eq!(picked(&app, win), vec![1, 2]);
        // Maj depuis l'ancre (2, la dernière cliquée avec Ctrl) jusqu'à 0.
        app.pick(win, 0, true, false);
        assert_eq!(picked(&app, win), vec![2, 0]);
        app.pick_all(win);
        assert_eq!(picked(&app, win), vec![1, 3, 2, 0]);
        app.clear_selection();
        assert!(picked(&app, win).is_empty());
    }

    #[test]
    fn appui_simple_dans_la_selection_la_garde_puis_la_reduit() {
        let (mut app, win) = desk(&[(0, 0), (0, 1), (0, 2)]);
        app.pick_all(win);
        app.cursor.insert(win, center(0, 1));
        let _ = app.update_inner(Msg::Desk(DMsg::IconPress(win, 1)));
        assert_eq!(picked(&app, win), vec![0, 1, 2], "gardée pour un glisser");
        let _ = app.update_inner(Msg::Released);
        assert_eq!(picked(&app, win), vec![1], "relâchée sans glisser");
    }

    #[test]
    fn lasso_depuis_le_fond() {
        let (mut app, win) = desk(&[(0, 0), (0, 1), (2, 2)]);
        app.cursor.insert(win, Point::new(10.0, 10.0));
        assert!(!app.tracks_pointer());
        let _ = app.update_inner(Msg::Desk(DMsg::Press(win)));
        // Sans suivi, l'abonnement écarterait les mouvements du pointeur.
        assert!(app.tracks_pointer(), "le lasso suit le pointeur");
        let _ = app.update_inner(Msg::Cursor(win, center(0, 1)));
        assert_eq!(picked(&app, win), vec![0, 1]);
        let _ = app.update_inner(Msg::Released);
        assert_eq!(picked(&app, win), vec![0, 1], "gardée au relâchement");
        assert!(!app.tracks_pointer(), "plus de suivi après le relâchement");
        // Un simple clic sur le fond vide la sélection.
        app.cursor.insert(win, Point::new(1200.0, 700.0));
        let _ = app.update_inner(Msg::Desk(DMsg::Press(win)));
        let _ = app.update_inner(Msg::Released);
        assert!(picked(&app, win).is_empty());
    }

    #[test]
    fn lasso_avec_ctrl_ajoute_a_la_selection() {
        let (mut app, win) = desk(&[(0, 0), (0, 1), (2, 2)]);
        app.pick(win, 2, false, false);
        app.mods = iced::keyboard::Modifiers::CTRL;
        app.cursor.insert(win, Point::new(10.0, 10.0));
        let _ = app.update_inner(Msg::Desk(DMsg::Press(win)));
        let _ = app.update_inner(Msg::Cursor(win, center(0, 0)));
        assert_eq!(picked(&app, win), vec![0, 2]);
    }

    /// Réponse de Hyprland après un lâcher : aucune fenêtre sous le pointeur.
    fn lacher(app: &mut App, win: Id, at: Point) {
        let _ = app.update_inner(Msg::Desk(DMsg::IconDropAt {
            win,
            icon: 0,
            at,
            window: None,
            keys: Default::default(),
        }));
    }

    #[test]
    fn glisser_la_selection_garde_les_ecarts() {
        // 0 et 1 l'une sous l'autre, 2 resté en place en (3, 1).
        let (mut app, win) = desk(&[(0, 0), (0, 1), (3, 1)]);
        app.pick(win, 0, false, false);
        app.pick(win, 1, false, true);
        app.cursor.insert(win, center(0, 0));
        let _ = app.update_inner(Msg::Desk(DMsg::IconPress(win, 0)));
        let _ = app.update_inner(Msg::Cursor(win, center(3, 0)));
        let _ = app.update_inner(Msg::Released);
        // Icônes de fichiers : Hyprland est d'abord interrogé (une fenêtre
        // HyprFiles sous le pointeur ?, MLG-515) ; ici, aucune fenêtre.
        lacher(&mut app, win, center(3, 0));
        assert_eq!(cell_of(&app, win, 0), (3, 0), "sous le pointeur");
        // Sa case voulue (3, 1) est prise par 2, restée en place : la case
        // libre la plus proche.
        let one = cell_of(&app, win, 1);
        assert_ne!(one, (3, 1));
        assert_eq!(cell_of(&app, win, 2), (3, 1));
        assert!(
            (one.0 as i32 - 3).abs() + (one.1 as i32 - 1).abs() == 1,
            "voisine de (3, 1) : {one:?}"
        );
        // Sans obstacle, l'écart est gardé.
        app.cursor.insert(win, center(3, 0));
        let _ = app.update_inner(Msg::Desk(DMsg::IconPress(win, 0)));
        let _ = app.update_inner(Msg::Cursor(win, center(5, 3)));
        let _ = app.update_inner(Msg::Released);
        lacher(&mut app, win, center(5, 3));
        assert_eq!(cell_of(&app, win, 0), (5, 3));
        let one_after = cell_of(&app, win, 1);
        assert_eq!(
            (one_after.0 as i32 - 5, one_after.1 as i32 - 3),
            (one.0 as i32 - 3, one.1 as i32)
        );
    }

    #[test]
    fn maj_fleche_etend_la_selection() {
        let (mut app, win) = desk(&[(0, 0), (0, 1), (0, 2)]);
        app.pick(win, 0, false, false);
        app.mods = iced::keyboard::Modifiers::SHIFT;
        let _ = app.navigate(
            win,
            &iced::keyboard::Key::Named(iced::keyboard::key::Named::ArrowDown),
        );
        let _ = app.navigate(
            win,
            &iced::keyboard::Key::Named(iced::keyboard::key::Named::ArrowDown),
        );
        assert_eq!(picked(&app, win), vec![0, 1, 2]);
        app.mods = iced::keyboard::Modifiers::CTRL;
        app.clear_selection();
        let _ = app.navigate(win, &iced::keyboard::Key::Character("a".into()));
        assert_eq!(picked(&app, win), vec![0, 1, 2], "Ctrl+A");
    }
}
