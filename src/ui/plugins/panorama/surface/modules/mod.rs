//! Modules du plugin Panorama, côté écran : la bande du profil Raccourcis
//! (modules côte à côte, défilement de côté, tuile « + » et catalogue),
//! une tuile par module, et leurs réglages (appui long sur une tuile).
//! La logique est dans `crate::panorama::modules`.
mod hue;
mod meteo;
mod news;
mod notes;
pub(super) mod quicklook;
mod settings;
mod streamdeck;
mod terminal;
mod voice;
mod youtube;

use std::time::Instant;

use iced::widget::{Space, button, column, container, row, text};
use iced::{Alignment, Border, Element, Length, Size, Task};

use super::{App, Msg, PMsg, fx, wrap};

/// Élargit les tuiles en proportion quand elles laissent un vide dans `room` ;
/// plus larges que la bande, elles gardent leur taille et la bande défile.
fn spread(widths: &mut [f32], room: f32) {
    let total: f32 = widths.iter().sum();
    if total > 0.0 && total < room {
        for w in widths {
            *w *= room / total;
        }
    }
}

impl App {
    /// Messages des modules, répartis entre eux.
    pub(super) fn panorama_modules_update(&mut self, m: PMsg) -> Task<Msg> {
        match m {
            PMsg::HueRooms(..)
            | PMsg::HueSet(..)
            | PMsg::HueLight(..)
            | PMsg::HueDrag(..)
            | PMsg::HueLightDrag(..)
            | PMsg::HueFocus(_)
            | PMsg::HueRelease => self.panorama_hue_update(m),
            PMsg::NotesOpen | PMsg::NotesOpened(_) => self.panorama_notes_update(m),
            PMsg::MeteoRead(_) | PMsg::MeteoRefresh => self.panorama_meteo_update(m),
            PMsg::NewsRead(..) | PMsg::NewsRefresh | PMsg::NewsOpen(_) => {
                self.panorama_news_update(m)
            }
            PMsg::YoutubeRead(..)
            | PMsg::YoutubeRefresh
            | PMsg::YoutubeOpen(_)
            | PMsg::YoutubeSort(_) => self.panorama_youtube_update(m),
            PMsg::LookRead(..) | PMsg::LookFocus(_) | PMsg::LookOpen => {
                self.panorama_look_update(m)
            }
            PMsg::ModulesEdit(on) => {
                self.panorama.last_press = Some(Instant::now());
                self.panorama.modules_edit = on;
                Task::none()
            }
            PMsg::ModuleToggle(id) => {
                self.panorama.last_press = Some(Instant::now());
                let save = self.panorama_save_cfg(|c| c.design.toggle_module(&id));
                // Tuile Hue, tuile Météo ajoutées : relevé aussitôt.
                let read = match id.as_str() {
                    "hue" => self.panorama_hue_refresh(),
                    "meteo" if self.panorama_meteo_shown() => self.panorama_meteo_refresh(),
                    "news" => self.panorama_news_tick(),
                    "youtube" => self.panorama_youtube_tick(),
                    "quicklook" => self.panorama_look_tick(),
                    _ => Task::none(),
                };
                Task::batch([save, read])
            }
            _ => Task::none(),
        }
    }

    /// Tuile d'un module du catalogue, à la taille donnée (bande des
    /// modules, zone d'accueil du côte à côte).
    pub(super) fn panorama_module_body<'a>(
        &'a self,
        screen: &str,
        id: &str,
        inner: Size,
    ) -> Element<'a, Msg> {
        let (_, fg, accent) = self.panorama_palette();
        let d = &self.cfg.general.panorama.design;
        let target = self.panorama_target(screen);
        match id {
            "notes" => self.panorama_notes(inner),
            "terminal" => self.panorama_terminal(screen, inner),
            "hue" => self.panorama_hue(inner, target),
            "voice" => self.panorama_voice_module(inner),
            "meteo" => self.panorama_meteo(inner),
            "news" => self.panorama_news(inner),
            "youtube" => self.panorama_youtube(inner),
            "playlist" => self.panorama_playlist(inner, target),
            "calendar" => self.panorama_calendar(inner),
            "media" => self.panorama_compact_media(inner, target),
            "clock" => {
                let z = crate::panorama::layout::zones(inner.width, inner.height, None);
                self.panorama_clock(&z, fg)
            }
            "system" => super::instruments::metrics(
                &d.system_style,
                &self.panorama.sys,
                &self.panorama.history,
                d.history_seconds as usize,
                (fg, accent),
                self.panorama_font(),
                d.text_scale,
                self.panorama_graph_phase(),
            ),
            "streamdeck" => self.panorama_streamdeck(screen, inner),
            "quicklook" => self.panorama_quicklook(inner),
            _ => Space::new().into(),
        }
    }

    /// Bande du profil Raccourcis : les modules côte à côte (largeur selon
    /// le module), qui défilent de côté, puis une tuile « + » pour en
    /// ajouter ou retirer (catalogue à cocher).
    pub(super) fn panorama_modules<'a>(&'a self, screen: &str, size: Size) -> Element<'a, Msg> {
        let (bg, fg, accent) = self.panorama_palette();
        let d = &self.cfg.general.panorama.design;
        let gap = d.gap.min(16.0);
        // Hauteur des tuiles : la zone, barre de défilement (sous) comprise.
        let h = (size.height - 14.0).max(60.0);
        let card = move |body: Element<'a, Msg>, w: f32| -> Element<'a, Msg> {
            container(body)
                .width(w)
                .height(h)
                .clip(true)
                .style(move |_| container::Style {
                    background: Some(fx::alpha(bg, d.card_opacity.max(0.06)).into()),
                    border: Border {
                        radius: d.radius.min(18.0).into(),
                        width: 1.0,
                        color: fx::alpha(fg, d.border_opacity.max(0.12)),
                    },
                    ..Default::default()
                })
                .into()
        };
        let square = |label: String,
                      icon: &str,
                      on: bool,
                      (w, h): (f32, f32),
                      msg: Msg|
         -> Element<'a, Msg> {
            // Glyphe intégré, teinté (pas d'icône du thème : elle peut manquer).
            let g = (w.min(h) * 0.34).min(84.0);
            let glyph: Element<'a, Msg> = match crate::ui::icons::get(icon) {
                Some(h) => iced::widget::svg(h)
                    .width(g)
                    .height(g)
                    .style(move |_, _| iced::widget::svg::Style { color: Some(fg) })
                    .into(),
                None => text(if icon == "list-add" { "+" } else { "•" })
                    .size(g * 1.2)
                    .color(fg)
                    .into(),
            };
            self.panorama_feedback(
                button(
                    container(
                        column![
                            glyph,
                            text(label)
                                .size((w * 0.085).clamp(13.0, 22.0) * d.text_scale)
                                .color(fg)
                                .wrapping(text::Wrapping::None)
                        ]
                        .spacing(8)
                        .align_x(Alignment::Center),
                    )
                    .center_x(Length::Fill)
                    .center_y(Length::Fill),
                )
                .width(w)
                .height(h)
                .padding(6)
                .on_press(msg)
                .style(move |_, st| button::Style {
                    background: Some(
                        fx::alpha(
                            accent,
                            if matches!(st, button::Status::Pressed) {
                                0.55
                            } else if on {
                                0.35
                            } else {
                                0.1
                            },
                        )
                        .into(),
                    ),
                    border: Border {
                        radius: 14.0.into(),
                        width: if on { 2.0 } else { 1.0 },
                        color: fx::alpha(if on { accent } else { fg }, if on { 0.9 } else { 0.2 }),
                    },
                    text_color: fg,
                    ..Default::default()
                }),
            )
        };
        let mut strip = row![].spacing(gap).align_y(Alignment::Center);
        if self.panorama.modules_edit {
            // Catalogue : des tuiles sur toute la zone ; un appui ajoute ou
            // retire, « Terminé » referme. L'appui long sur un module ouvre ses
            // réglages.
            let current = d.modules();
            let n = crate::panorama::modules::CATALOGUE.len() + 1;
            let (cols, rows) = super::video::tiling(n, size.width, size.height, gap);
            let side = (
                (size.width - gap * (cols - 1) as f32) / cols as f32,
                (size.height - gap * (rows - 1) as f32) / rows as f32,
            );
            let mut items: Vec<Element<'a, Msg>> = crate::panorama::modules::CATALOGUE
                .iter()
                .map(|(id, label, icon)| {
                    let tile = square(
                        crate::i18n::tr(label).to_string(),
                        icon,
                        current.iter().any(|m| m == id),
                        side,
                        wrap(PMsg::ModuleToggle(id.to_string())),
                    );
                    super::hold::hold(
                        tile,
                        wrap(PMsg::ModuleSettings(Some((
                            screen.to_string(),
                            id.to_string(),
                        )))),
                    )
                    .into()
                })
                .collect();
            items.push(square(
                crate::i18n::tr("Terminé").to_string(),
                "object-select",
                false,
                side,
                wrap(PMsg::ModulesEdit(false)),
            ));
            let mut grid = column![].spacing(gap);
            let mut it = items.into_iter();
            for _ in 0..rows {
                let mut line = row![].spacing(gap);
                for e in it.by_ref().take(cols) {
                    line = line.push(e);
                }
                grid = grid.push(line);
            }
            return container(grid)
                .width(Length::Fill)
                .height(Length::Fill)
                .center_y(Length::Fill)
                .into();
        } else {
            let plus = (h * 0.42).min(120.0);
            let modules = d.modules();
            let mut widths: Vec<f32> = Vec::with_capacity(modules.len());
            for m in &modules {
                // Largeur selon le module : Hue et Système plus larges. Au
                // plus la bande moins la tuile « + » : en portrait, un carré
                // serait plus large que l'écran (le pavé du Stream Deck passe
                // alors à trois colonnes).
                let w = match m.as_str() {
                    "hue" => h * 1.8,
                    "system" | "playlist" => h * 1.4,
                    "media" | "calendar" => h * 1.15,
                    "news" | "youtube" | "quicklook" => h * 1.6,
                    _ => h,
                }
                .min((size.width - gap - plus).max(120.0));
                widths.push(w);
            }
            spread(&mut widths, size.width - plus - gap * modules.len() as f32);
            for (m, w) in modules.into_iter().zip(widths) {
                let body = self.panorama_module_body(screen, &m, Size::new(w, h));
                // L'appui long sur la tuile ouvre les réglages du module.
                let tile: Element<'a, Msg> = super::hold::hold(
                    card(body, w),
                    wrap(PMsg::ModuleSettings(Some((screen.to_string(), m.clone())))),
                )
                .into();
                strip = strip.push(tile);
            }
            strip = strip.push(square(
                crate::i18n::tr("Modules").to_string(),
                "list-add",
                false,
                (plus, h),
                wrap(PMsg::ModulesEdit(true)),
            ));
        }
        // Défile au doigt, n'importe où sur la bande (pas seulement sa barre).
        super::drag::drag_scroll(
            iced::widget::scrollable(strip)
                .width(Length::Fill)
                .height(Length::Fill)
                .direction(iced::widget::scrollable::Direction::Horizontal(
                    iced::widget::scrollable::Scrollbar::new()
                        .width(4)
                        .scroller_width(4)
                        .spacing(8),
                )),
        )
        .into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tuiles_etalees() {
        let mut w = [600.0, 300.0];
        spread(&mut w, 1800.0);
        assert_eq!(w, [1200.0, 600.0]);
        // Plus large que la bande : elle défile, rien ne change.
        let mut w = [900.0, 1000.0];
        spread(&mut w, 1800.0);
        assert_eq!(w, [900.0, 1000.0]);
        spread(&mut [], 100.0);
    }
}
