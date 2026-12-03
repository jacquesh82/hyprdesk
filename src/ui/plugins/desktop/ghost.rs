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
        if self.drag_ghost.is_some() {
            return Task::none();
        }
        let Some(output) = self.surfaces.get(&desk).cloned() else {
            return Task::none();
        };
        let id = Id::unique();
        self.drag_ghost = Some(Ghost { id, desk });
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
        let active = self.drag.as_ref().is_some_and(|d| d.active);
        match self.drag_ghost {
            Some(g) if !active => {
                self.drag_ghost = None;
                iced::window::close(g.id)
            }
            _ => Task::none(),
        }
    }

    pub(in crate::ui) fn is_drag_ghost(&self, id: Id) -> bool {
        self.drag_ghost.is_some_and(|g| g.id == id)
    }

    /// L'icône glissée (et le nombre d'icônes qui la suivent) sous le
    /// pointeur. La surface couvre l'écran comme le bureau : mêmes
    /// coordonnées.
    pub(in crate::ui) fn view_drag_ghost(&self) -> Element<'_, Msg> {
        let mut layers: Vec<Element<'_, Msg>> = Vec::new();
        if let (Some(g), Some(d)) = (self.drag_ghost, self.drag.as_ref().filter(|d| d.active))
            && let Some(p) = self.cursor.get(&g.desk)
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

#[cfg(test)]
mod tests {
    use crate::ui::Msg;
    use crate::ui::plugins::desktop::selection::tests::{center, desk};

    #[test]
    fn le_fantome_vit_le_temps_du_glisser() {
        let (mut app, win) = desk(&[(0, 0), (2, 2)]);
        app.cursor.insert(win, center(0, 0));
        let _ = app.update_inner(Msg::IconPress(win, 0));
        assert!(app.drag_ghost.is_none(), "un appui seul ne glisse pas");
        let _ = app.update_inner(Msg::Cursor(win, center(3, 0)));
        let ghost = app.drag_ghost.expect("glisser parti : fantôme ouvert");
        assert_eq!(ghost.desk, win);
        assert!(app.is_drag_ghost(ghost.id));
        // L'icône suit le pointeur sur le fantôme, pas sur le bureau.
        let _ = app.update_inner(Msg::Released);
        let _ = app.sync_drag_ghost();
        assert!(app.drag_ghost.is_none(), "relâché : fantôme fermé");
    }
}
