//! Icône glissée au-dessus des fenêtres (MLG-515).
//!
//! Le bureau est dessous les fenêtres : l'icône qui suit le pointeur passait
//! sous HyprFiles au moment d'y être lâchée. Pendant un glisser, elle est
//! dessinée sur une surface à part, en couche « overlay », transparente au
//! pointeur : l'appui reste au bureau, qui reçoit mouvements et relâchement.

use iced::widget::{Stack, container, pin, text};
use iced::window::Id;
use iced::{Border, Color, Element, Length, Task};
use iced_layershell::reexport::{
    Anchor as LsAnchor, KeyboardInteractivity, Layer, NewLayerShellSettings, OutputOption,
};

use super::DMsg;
use crate::ui::{App, Msg, color};

/// Surface du fantôme et bureau d'où part le glisser.
#[derive(Debug, Clone, Copy)]
pub(in crate::ui) struct Ghost {
    pub(in crate::ui) id: Id,
    pub(in crate::ui) desk: Id,
}

impl App {
    /// Le glisser d'une icône vient de partir de `desk` : le fantôme s'ouvre
    /// sur son écran.
    pub(in crate::ui) fn ghost_open(&mut self, desk: Id) -> Task<Msg> {
        if self.desk.ghost.is_some() {
            return Task::none();
        }
        let Some(output) = self.surfaces.get(&desk).cloned() else {
            return Task::none();
        };
        let id = Id::unique();
        self.desk.ghost = Some(Ghost { id, desk });
        Task::done(Msg::NewLayerShell {
            settings: NewLayerShellSettings {
                size: Some((0, 0)),
                layer: Layer::Overlay,
                anchor: LsAnchor::Top | LsAnchor::Bottom | LsAnchor::Left | LsAnchor::Right,
                exclusive_zone: Some(-1),
                keyboard_interactivity: KeyboardInteractivity::None,
                output_option: OutputOption::OutputName(output),
                events_transparent: true,
                namespace: Some("hyprdesk-drag".into()),
                ..Default::default()
            },
            id,
        })
    }

    /// Plus de glisser actif : le fantôme se ferme.
    pub(in crate::ui) fn sync_drag_ghost(&mut self) -> Task<Msg> {
        if self.fenetre {
            return Task::none();
        }
        let active = self.desk.drag.as_ref().is_some_and(|d| d.active);
        match self.desk.ghost {
            Some(g) if !active => {
                self.desk.ghost = None;
                iced::window::close(g.id)
            }
            _ => Task::none(),
        }
    }

    pub(in crate::ui) fn is_drag_ghost(&self, id: Id) -> bool {
        self.desk.ghost.is_some_and(|g| g.id == id)
    }

    pub(in crate::ui) fn is_files_ghost(&self, id: Id) -> bool {
        self.files_ghost_surface() == Some(id)
    }

    /// L'icône glissée (et le nombre d'icônes qui la suivent) sous le
    /// pointeur. La surface couvre l'écran comme le bureau : mêmes
    /// coordonnées.
    pub(in crate::ui) fn view_drag_ghost(&self) -> Element<'_, Msg> {
        let mut layers: Vec<Element<'_, Msg>> = Vec::new();
        if let (Some(g), Some(d)) = (
            self.desk.ghost,
            self.desk.drag.as_ref().filter(|d| d.active),
        ) && let Some(p) = self.cursor.get(&g.desk)
            && let Some(def) = self.cfg.icons.get(d.icon)
        {
            let half = self.cfg.general.grid.cell as f32 / 2.0;
            layers.push(
                pin(self.icon_cell(g.desk, d.icon, def, 1.0, false))
                    .x(p.x - half)
                    .y(p.y - half)
                    .into(),
            );
            let count = self.moving_icons(g.desk, d.icon).len();
            if count > 1 {
                let accent = color(self.cfg.general.theme.accent, 1.0);
                layers.push(
                    pin(container(
                        text(count.to_string())
                            .font(self.ui_font(iced::font::Weight::Semibold))
                            .size(crate::ui::tokens::ts(12.0))
                            .color(Color::WHITE),
                    )
                    .padding([2, 8])
                    .style(move |_| container::Style {
                        background: Some(accent.into()),
                        border: Border::default().rounded(11),
                        ..Default::default()
                    }))
                    .x(p.x + half - 22.0)
                    .y(p.y - half)
                    .into(),
                );
            }
        }
        Stack::with_children(layers)
            .width(Length::Fill)
            .height(Length::Fill)
            .into()
    }
}

/// Éléments glissés hors de HyprFiles (MLG-515) : HyprFiles ne dessine que
/// dans sa fenêtre, le bureau dessine leur icône au-dessus de tout. Le
/// pointeur appartient à HyprFiles pendant le glissé : sa position est
/// demandée à Hyprland à chaque trame.
#[derive(Debug, Clone)]
pub(in crate::ui) struct FilesGhost {
    paths: Vec<std::path::PathBuf>,
    /// Image du premier élément, celle de son icône sur le bureau, et
    /// l'extension en pastille sur l'icône d'une application.
    image: Option<(std::path::PathBuf, Option<String>)>,
    /// Pointeur, en coordonnées globales.
    at: Option<(f32, f32)>,
    /// Surface et écran où elle est ouverte.
    surface: Option<(Id, String)>,
    /// Garde-fou : HyprFiles arrêté en plein glissé ne laisse pas l'icône.
    since: std::time::Instant,
}

/// Intervalle de suivi du pointeur.
pub(in crate::ui) const FILES_GHOST_TICK: std::time::Duration =
    std::time::Duration::from_millis(16);

impl App {
    /// `drag-ghost show <uri>…` ou `drag-ghost hide`, reçue de HyprFiles.
    pub(in crate::ui) fn files_ghost_request(&mut self, rest: &str) -> Task<Msg> {
        match hyprdesk_files::bridge::parse_ghost(rest) {
            Some(paths) if !paths.is_empty() => {
                // L'image d'une icône de fichier du bureau : même règle que
                // HyprFiles (hyprdesk_files::icons), lue hors de l'interface.
                let first = paths[0].clone();
                let theme = self.cfg.general.icon_theme.clone();
                let px = crate::ui::icon_px(
                    f32::from(self.cfg.general.grid.icon_size),
                    self.icon_scale(),
                );
                let look = Task::perform(
                    async move {
                        let asked = first.clone();
                        let look = tokio::task::spawn_blocking(move || {
                            crate::launch::file_look(&asked, theme.as_deref(), px)
                        })
                        .await
                        .unwrap_or_default();
                        (first, look)
                    },
                    |(path, (image, badge))| Msg::Desk(DMsg::GhostImage(path, image, badge)),
                );
                let surface = self.desk.files_ghost.take().and_then(|g| g.surface);
                self.desk.files_ghost = Some(FilesGhost {
                    paths,
                    image: None,
                    at: None,
                    surface,
                    since: std::time::Instant::now(),
                });
                Task::batch([look, self.files_ghost_tick()])
            }
            Some(_) => self.files_ghost_hide(),
            None => Task::none(),
        }
    }

    /// Image du premier élément trouvée (s'il est toujours glissé).
    pub(in crate::ui) fn files_ghost_image(
        &mut self,
        path: std::path::PathBuf,
        image: Option<std::path::PathBuf>,
        badge: Option<String>,
    ) {
        if let Some(g) = self.desk.files_ghost.as_mut()
            && g.paths.first() == Some(&path)
        {
            g.image = image.map(|i| (i, badge));
        }
    }

    pub(in crate::ui) fn files_ghost_hide(&mut self) -> Task<Msg> {
        match self.desk.files_ghost.take().and_then(|g| g.surface) {
            Some((id, _)) => iced::window::close(id),
            None => Task::none(),
        }
    }

    /// Trame : le pointeur est redemandé à Hyprland.
    pub(in crate::ui) fn files_ghost_tick(&mut self) -> Task<Msg> {
        let Some(g) = &self.desk.files_ghost else {
            return Task::none();
        };
        if g.since.elapsed() > std::time::Duration::from_secs(60) {
            return self.files_ghost_hide();
        }
        Task::perform(
            async {
                tokio::task::spawn_blocking(crate::hypr::cursor_pos)
                    .await
                    .ok()
                    .flatten()
            },
            |at| Msg::Desk(DMsg::GhostAt(at)),
        )
    }

    /// Pointeur connu : l'icône le suit, et change d'écran avec lui.
    pub(in crate::ui) fn files_ghost_at(&mut self, at: Option<(f32, f32)>) -> Task<Msg> {
        let Some((x, y)) = at else {
            return Task::none();
        };
        let monitor = self
            .monitors
            .iter()
            .find(|m| x >= m.x && y >= m.y && x < m.x + m.width as f32 && y < m.y + m.height as f32)
            .map(|m| m.name.clone());
        let Some(g) = self.desk.files_ghost.as_mut() else {
            return Task::none();
        };
        g.at = Some((x, y));
        if g.surface.as_ref().map(|s| &s.1) == monitor.as_ref() {
            return Task::none();
        }
        let mut tasks = Vec::new();
        if let Some((old, _)) = g.surface.take() {
            tasks.push(iced::window::close(old));
        }
        if let Some(name) = monitor {
            let id = Id::unique();
            g.surface = Some((id, name.clone()));
            tasks.push(Task::done(Msg::NewLayerShell {
                settings: NewLayerShellSettings {
                    size: Some((0, 0)),
                    layer: Layer::Overlay,
                    anchor: LsAnchor::Top | LsAnchor::Bottom | LsAnchor::Left | LsAnchor::Right,
                    exclusive_zone: Some(-1),
                    keyboard_interactivity: KeyboardInteractivity::None,
                    output_option: OutputOption::OutputName(name),
                    events_transparent: true,
                    namespace: Some("hyprdesk-drag".into()),
                    ..Default::default()
                },
                id,
            }));
        }
        Task::batch(tasks)
    }

    /// Surface du fantôme de HyprFiles, à redessiner à chaque trame.
    pub(in crate::ui) fn files_ghost_surface(&self) -> Option<Id> {
        self.desk
            .files_ghost
            .as_ref()?
            .surface
            .as_ref()
            .map(|s| s.0)
    }

    /// L'icône du premier élément, son nom, et leur nombre s'ils sont plusieurs.
    pub(in crate::ui) fn view_files_ghost(&self) -> Element<'_, Msg> {
        let mut layers: Vec<Element<'_, Msg>> = Vec::new();
        if let Some(g) = &self.desk.files_ghost
            && let (Some((x, y)), Some((_, name))) = (g.at, g.surface.as_ref())
            && let Some(m) = self.monitors.iter().find(|m| &m.name == name)
        {
            let th = &self.cfg.general.theme;
            let size = self.cfg.general.grid.icon_size as f32;
            let (px, py) = (x - m.x, y - m.y);
            let icon: Element<'_, Msg> = match &g.image {
                Some((path, _)) if path.extension().is_some_and(|e| e == "svg") => {
                    iced::widget::svg(iced::widget::svg::Handle::from_path(path))
                        .width(size)
                        .height(size)
                        .into()
                }
                Some((path, _)) => {
                    iced::widget::image(iced::widget::image::Handle::from_path(path))
                        .width(size)
                        .height(size)
                        .into()
                }
                None => iced::widget::Space::new().width(size).height(size).into(),
            };
            layers.push(pin(icon).x(px - size / 2.0).y(py - size / 2.0).into());
            // Icône de l'application qui ouvre le fichier : son extension en
            // capsule, comme sur le bureau (HIG ICO-11).
            if let Some((_, Some(badge))) = &g.image {
                let (bg, ink) = (color(th.bg, 0.85), color(th.fg, 1.0));
                layers.push(
                    pin(container(
                        container(
                            text(badge.clone())
                                .font(self.ui_font(iced::font::Weight::Semibold))
                                .size(crate::ui::tokens::ts(10.0))
                                .color(ink)
                                .wrapping(iced::widget::text::Wrapping::None),
                        )
                        .padding([1, 6])
                        .style(move |_| container::Style {
                            background: Some(bg.into()),
                            border: Border::default().rounded(10),
                            ..Default::default()
                        }),
                    )
                    .width(size)
                    .align_x(iced::Alignment::Center))
                    .x(px - size / 2.0)
                    .y(py + size / 2.0 - 16.0)
                    .into(),
                );
            }
            let label = g
                .paths
                .first()
                .and_then(|p| p.file_name())
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            let (bg, fg) = (color(th.bg, 0.85), color(th.fg, 1.0));
            layers.push(
                pin(container(
                    text(label)
                        .font(self.ui_font(iced::font::Weight::Medium))
                        .size(crate::ui::tokens::ts(12.0))
                        .color(fg)
                        .wrapping(iced::widget::text::Wrapping::None),
                )
                .padding([2, 8])
                .max_width(220)
                .clip(true)
                .style(move |_| container::Style {
                    background: Some(bg.into()),
                    border: Border::default().rounded(8),
                    ..Default::default()
                }))
                .x(px - size / 2.0)
                .y(py + size / 2.0 + 4.0)
                .into(),
            );
            if g.paths.len() > 1 {
                let accent = color(th.accent, 1.0);
                layers.push(
                    pin(container(
                        text(g.paths.len().to_string())
                            .font(self.ui_font(iced::font::Weight::Semibold))
                            .size(crate::ui::tokens::ts(12.0))
                            .color(Color::WHITE),
                    )
                    .padding([2, 8])
                    .style(move |_| container::Style {
                        background: Some(accent.into()),
                        border: Border::default().rounded(11),
                        ..Default::default()
                    }))
                    .x(px + size / 2.0 - 12.0)
                    .y(py - size / 2.0 - 6.0)
                    .into(),
                );
            }
        }
        Stack::with_children(layers)
            .width(Length::Fill)
            .height(Length::Fill)
            .into()
    }
}

#[cfg(test)]
mod tests {
    use crate::ui::Msg;
    use crate::ui::desktop::DMsg;
    use crate::ui::desktop::selection::tests::{center, desk};

    #[test]
    fn le_fantome_vit_le_temps_du_glisser() {
        let (mut app, win) = desk(&[(0, 0), (2, 2)]);
        app.cursor.insert(win, center(0, 0));
        let _ = app.update_inner(Msg::Desk(DMsg::IconPress(win, 0)));
        assert!(app.desk.ghost.is_none(), "un appui seul ne glisse pas");
        let _ = app.update_inner(Msg::Cursor(win, center(3, 0)));
        let ghost = app.desk.ghost.expect("glisser parti : fantôme ouvert");
        assert_eq!(ghost.desk, win);
        assert!(app.is_drag_ghost(ghost.id));
        // L'icône suit le pointeur sur le fantôme, pas sur le bureau.
        let _ = app.update_inner(Msg::Released);
        let _ = app.sync_drag_ghost();
        assert!(app.desk.ghost.is_none(), "relâché : fantôme fermé");
    }

    #[test]
    fn le_fantome_de_hyprfiles_suit_le_pointeur_d_ecran_en_ecran() {
        let (mut app, _) = desk(&[]);
        let mut second = app.monitors[0].clone();
        second.name = format!("{}-2", second.name);
        second.x = 1280.0;
        app.monitors.push(second.clone());
        let _ = app.files_ghost_request("show file:///tmp/a%20b.txt file:///tmp/c");
        assert!(app.desk.files_ghost.is_some());
        assert_eq!(
            app.files_ghost_surface(),
            None,
            "pas de surface avant le pointeur"
        );
        let _ = app.files_ghost_at(Some((100.0, 100.0)));
        let first = app
            .files_ghost_surface()
            .expect("surface sur le premier écran");
        assert!(app.is_files_ghost(first));
        // Même écran : même surface.
        let _ = app.files_ghost_at(Some((900.0, 300.0)));
        assert_eq!(app.files_ghost_surface(), Some(first));
        // Autre écran : une autre surface, là-bas.
        let _ = app.files_ghost_at(Some((1500.0, 300.0)));
        let other = app.files_ghost_surface().unwrap();
        assert_ne!(other, first);
        let _ = app.files_ghost_request("hide");
        assert!(app.desk.files_ghost.is_none());
        // Demande illisible : rien ne change.
        let _ = app.files_ghost_request("jump");
        assert!(app.desk.files_ghost.is_none());
    }
}
