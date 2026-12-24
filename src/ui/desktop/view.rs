//! Dessin des icônes du bureau, de celles qu'on glisse et du lasso.

use iced::widget::{Stack, column, container, mouse_area, pin};
use iced::window::Id;
use iced::{Alignment, Background, Border, Color, Element, Length, Padding, mouse};

use super::DMsg;
use crate::config::IconDef;
use crate::i18n::text;
use crate::ui::{App, IconImg, Msg, color, design, icons};

impl App {
    pub(in crate::ui) fn icon_cell(
        &self,
        win: Id,
        idx: usize,
        def: &IconDef,
        t: f32,
        ghost: bool,
    ) -> Element<'_, Msg> {
        let g = &self.cfg.general;
        let th = &g.theme;
        let size = g.grid.icon_size as f32;
        let alpha = if ghost { t * 0.5 } else { t };
        let img: Element<'_, Msg> = match self.img_element(
            self.desk.imgs.get(idx).copied().unwrap_or(IconImg::None),
            size,
            alpha,
        ) {
            Some(e) => e,
            None => icons::fallback_icon(
                def.label.as_deref().unwrap_or_default(),
                size,
                color(th.accent, alpha),
                Color {
                    a: alpha,
                    ..design::on_accent(color(th.accent, 1.0), color(th.fg, 1.0), color(th.bg, 1.0))
                },
                self.title_font(),
            ),
        };
        // Fichier dont le thème n'a pas l'icône du type : l'icône de
        // l'application qui l'ouvre, son extension en capsule sur le bas
        // (HIG ICO-11). La capsule grossit et s'estompe avec l'image.
        let img = match self.desk.icons.get(idx).and_then(|r| r.badge.clone()) {
            Some(badge) => {
                let (bg, ink) = (color(th.bg, 0.85 * alpha), color(th.fg, alpha));
                iced::widget::stack![
                    img,
                    container(
                        container(
                            text(badge)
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
                    .height(size)
                    .align_x(Alignment::Center)
                    .align_y(Alignment::End)
                ]
                .into()
            }
            None => img,
        };
        let label = self
            .desk
            .icons
            .get(idx)
            .map(|r| r.label.clone())
            .unwrap_or_else(|| def.label.clone().unwrap_or_default());
        let fg = color(th.fg, alpha);
        let selected = self.is_picked(win, idx);
        let hover = self.hover_value(&format!("desktop:{win:?}:{idx}"));
        let hl = if selected {
            Some(color(th.accent, 0.45 * t))
        } else if hover > 0.0 {
            Some(color(th.fg, 0.09 * t * hover))
        } else {
            None
        };
        let cell = g.grid.cell as f32;
        let label = two_line_label(&label, cell - 12.0 - 14.0, g.font_size);
        // Deux lignes au plus ; la cellule s'allonge pour les contenir, la
        // sélection couvre donc tout le nom (une hauteur fixe le rognait).
        let line = g.font_size * 1.3;
        let body = container(
            column![
                iced::widget::float(img).scale(1.0 + hover * 0.07),
                container(
                    text(label)
                        .font(self.font)
                        .size(g.font_size)
                        .line_height(iced::widget::text::LineHeight::Absolute(line.into()))
                        .color(fg)
                        .align_x(Alignment::Center)
                        .width(Length::Fill)
                )
                .max_height(2.0 * line + 6.0)
                .clip(true)
                .padding([3, 7])
                .style(move |_| container::Style {
                    background: Some(Color::from_rgba(0.02, 0.03, 0.06, 0.40 * alpha).into()),
                    border: Border::default().rounded(7),
                    ..Default::default()
                })
            ]
            .spacing(9)
            .align_x(Alignment::Center),
        )
        .width(cell)
        // Centré dans la cellule pour une ligne, comme avant ; la seconde
        // ligne allonge la cellule vers le bas.
        .padding({
            let one_line = 6.0 + size + 9.0 + line + 6.0 + 6.0;
            let v = 6.0 + ((cell - one_line) / 2.0).max(0.0);
            Padding {
                top: v,
                bottom: v,
                left: 6.0,
                right: 6.0,
            }
        })
        .style(move |_| container::Style {
            background: hl.map(Background::Color),
            border: Border::default()
                .rounded(16)
                .width(if selected { 1.0 } else { 0.0 })
                .color(color(th.accent, 0.6 * t)),
            // Ombre de texte simulée par un fond léger quand rien n'est survolé.
            ..Default::default()
        });
        mouse_area(body)
            .on_press(Msg::Desk(DMsg::IconPress(win, idx)))
            .on_right_press(Msg::Desk(DMsg::IconContext(win, idx)))
            .on_enter(Msg::Desk(DMsg::IconHover(Some((win, idx)))))
            .on_exit(Msg::Desk(DMsg::IconHover(None)))
            .interaction(mouse::Interaction::Pointer)
            .into()
    }

    pub(in crate::ui) fn view_icons(&self, win: Id, t: f32) -> Element<'_, Msg> {
        let g = &self.cfg.general.grid;
        let step = (g.cell + g.gap) as f32;
        let dragging = self
            .desk
            .drag
            .as_ref()
            .filter(|d| d.active && d.win == win)
            .map(|d| d.icon);
        // Toute la sélection part avec l'icône glissée (MLG-511).
        let moving = dragging
            .map(|icon| self.moving_icons(win, icon))
            .unwrap_or_default();
        let mut layers: Vec<Element<'_, Msg>> = Vec::new();
        for (idx, (c, r)) in self.placed(win) {
            let def = &self.cfg.icons[idx];
            let cell = self.icon_cell(win, idx, def, t, moving.contains(&idx));
            layers.push(
                pin(cell)
                    .x(g.margin as f32 + c as f32 * step)
                    .y(g.margin as f32 + r as f32 * step)
                    .into(),
            );
        }
        // L'icône qui suit le pointeur : sur le fantôme au-dessus des
        // fenêtres quand il est ouvert, ici sinon.
        let ghosted = self.desk.ghost.is_some_and(|g| g.desk == win);
        if let (Some(idx), Some(p), false) = (dragging, self.cursor.get(&win), ghosted) {
            let half = g.cell as f32 / 2.0;
            let def = &self.cfg.icons[idx];
            let (rl, rt, _, _) = self.reserved(win);
            layers.push(
                pin(self.icon_cell(win, idx, def, t, false))
                    .x(p.x - rl - half)
                    .y(p.y - rt - half)
                    .into(),
            );
            // Plusieurs icônes : leur nombre sur celle qui suit le pointeur.
            if moving.len() > 1 {
                let accent = color(self.cfg.general.theme.accent, t);
                layers.push(
                    pin(container(
                        text(moving.len().to_string())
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
                    .x(p.x - rl + half - 22.0)
                    .y(p.y - rt - half)
                    .into(),
                );
            }
        }
        if let Some(lasso) = self.view_desk_lasso(win) {
            layers.push(lasso);
        }
        Stack::with_children(layers)
            .width(Length::Fill)
            .height(Length::Fill)
            .into()
    }
}

/// Nom d'une icône du bureau borné à deux lignes de `width` pixels : au-delà,
/// coupé d'une ellipse (iced n'en pose pas). Estimation par largeur moyenne
/// de caractère ; le conteneur du nom rogne de toute façon à deux lignes.
fn two_line_label(label: &str, width: f32, font_size: f32) -> String {
    let per_line = (width / (font_size * 0.55)).floor().max(1.0) as usize;
    let max = 2 * per_line;
    if label.chars().count() <= max {
        return label.to_string();
    }
    let cut: String = label.chars().take(max - 1).collect();
    format!("{}…", cut.trim_end())
}

#[cfg(test)]
mod tests {
    use super::two_line_label;

    /// Nom d'icône du bureau : intact sur deux lignes, coupé d'une ellipse au-delà.
    #[test]
    fn nom_d_icone_sur_deux_lignes() {
        assert_eq!(two_line_label("Home folder", 70.0, 14.0), "Home folder");
        let long = two_line_label("Un nom de fichier vraiment très long.pdf", 70.0, 14.0);
        assert!(long.ends_with('…'), "{long}");
        assert!(long.chars().count() <= 18, "{long}");
    }
}
