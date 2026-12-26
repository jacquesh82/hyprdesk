//! Barre d'onglets d'un volet.
//!
//! Un onglet se reconnaît à sa forme : un contour arrondi en haut, posé sur
//! une bande plus sombre, qui contient son icône, son nom et sa croix.
//! L'onglet ouvert a le fond du volet et rejoint son en-tête, sans trait
//! entre les deux ; un liseré d'accent le coiffe.

use super::*;

const HEIGHT: f32 = 34.;
/// Largeur du nom, la même pour tous : les croix ne bougent pas.
const LABEL: f32 = 104.;
const RADIUS: f32 = 9.;

impl<'a> Ui<'a> {
    pub(super) fn tab_strip(self, browser: &'a Browser, pane_index: usize) -> El<'a> {
        let d = self.design;
        let pane = &browser.panes[pane_index];
        let mut tabs = row![].spacing(crate::tab_scroll::GAP);
        for (index, item) in pane.tabs.iter().enumerate() {
            tabs = tabs.push(self.tab(
                item,
                index,
                pane_index,
                index == pane.active,
                browser.active == pane_index,
            ));
        }
        // Le liseré du volet reste visible autour de la bande.
        container(
            container(
                // Barre de défilement par-dessus le pied des onglets : une
                // réserve dessous détacherait l'onglet ouvert de l'en-tête.
                scrollable(tabs)
                    .id(crate::tab_scroll::strip_id(self.id, pane_index))
                    .direction(scrollable::Direction::Horizontal(
                        scrollable::Scrollbar::new().width(3).scroller_width(3),
                    )),
            )
            .padding(iced::Padding::from([0, 8]).top(6))
            .width(Fill)
            .style(move |_| container::Style {
                background: fill(strip(d)),
                border: Border {
                    radius: iced::border::Radius::new(0).top(10),
                    ..Default::default()
                },
                ..Default::default()
            }),
        )
        .padding(iced::Padding::from([0, 1]).top(1))
        .width(Fill)
        .into()
    }

    /// `focused` : le volet de l'onglet est celui qui reçoit le clavier.
    /// Dans l'autre, un clic où que ce soit commence par l'activer.
    fn tab(
        self,
        item: &'a Tab,
        index: usize,
        pane_index: usize,
        active: bool,
        focused: bool,
    ) -> El<'a> {
        let d = self.design;
        let on = |action: TabAction| {
            Action::Tab(if focused {
                action
            } else {
                TabAction::Pane(pane_index)
            })
        };
        let ink = if active { d.ink } else { d.muted };
        let icon = match item.place() {
            Place::Local(path) if *path == self.app.roots.home => "home",
            Place::Local(_) => "folder",
            Place::Trash => "trash",
            Place::Recent => "recent",
            Place::Search { .. } => "search",
        };
        let label = location_label(item.place(), &self.app.roots.home, self.lang);
        // Coupé à la largeur mesurée ; le nom entier se lit au survol.
        let font = if active {
            d.typography.title
        } else {
            d.typography.body
        };
        let name = Element::new(Filename::new(label.clone(), font, self.size() - 1., ink));
        let name = tooltip(
            name,
            self.panel(self.body(label).size(12), d.raised, 7.)
                .padding([5, 8]),
            tooltip::Position::Bottom,
        )
        .gap(12)
        .delay(std::time::Duration::from_millis(750));
        // La croix est dans l'onglet : elle capture le clic avant lui.
        let close = tooltip(
            self.button(
                glyph("close", 13., ink),
                Some(on(TabAction::CloseTab(index))),
                false,
            )
            .padding(4),
            self.panel(self.body(self.tr_label("Close tab")).size(12), d.raised, 7.)
                .padding([5, 8]),
            tooltip::Position::Bottom,
        )
        .gap(6);
        let accent = if focused && active { d.accent } else { d.muted };
        let face = button(
            row![
                glyph(icon, 15., if active { accent } else { d.muted }),
                container(name).width(LABEL),
                close,
            ]
            .spacing(7)
            .height(Fill)
            .align_y(Alignment::Center),
        )
        .height(HEIGHT)
        .padding(iced::Padding::from([0, 6]).left(11))
        .on_press(self.act(on(TabAction::Tab(index))))
        .style(move |_, status| {
            let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
            button::Style {
                background: fill(if active {
                    d.surface
                } else if hovered {
                    mix(resting(d), d.accent, 0.16)
                } else {
                    resting(d)
                }),
                text_color: if hovered { d.ink } else { ink },
                border: Border {
                    color: if active {
                        mix(d.line, d.accent, 0.4)
                    } else {
                        d.line
                    },
                    width: 1.,
                    radius: iced::border::Radius::new(0).top(RADIUS),
                },
                ..Default::default()
            }
        });
        let bar = move |color: Color, height: f32| {
            container(Space::new().width(Fill).height(height)).style(move |_| container::Style {
                background: fill(color),
                border: Border {
                    radius: (height / 2.).floor().into(),
                    ..Default::default()
                },
                ..Default::default()
            })
        };
        let face: El<'a> = if active {
            // Le liseré en haut, et le trait du bas effacé : l'onglet et
            // l'en-tête ne font qu'un.
            stack![
                face,
                container(bar(accent, 3.)).padding([0., RADIUS]),
                container(bar(d.surface, 1.))
                    .padding([0, 1])
                    .height(Fill)
                    .align_y(alignment::Vertical::Bottom),
            ]
            .into()
        } else {
            face.into()
        };
        mouse_area(face)
            .on_right_press(self.act(on(TabAction::TabMenu(index))))
            .into()
    }
}

/// Fond de la bande : du ton du volet, vers le noir pour qu'elle paraisse
/// en creux, quel que soit l'écart entre les couleurs du thème.
fn strip(d: Design) -> Color {
    mix(d.surface, Color::BLACK, if d.dark { 0.34 } else { 0.12 })
}

/// Fond d'un onglet au repos : entre la bande et l'onglet ouvert.
fn resting(d: Design) -> Color {
    mix(strip(d), d.surface, 0.45)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn un_onglet_au_repos_reste_lisible() {
        for appearance in [Appearance::Dark, Appearance::Light] {
            let settings = crate::config::Settings {
                appearance,
                ..Default::default()
            };
            let d = Design::new(&settings, None, None);
            assert!(crate::theme::contrast(d.muted, resting(d)) >= 4.5);
        }
    }
}
