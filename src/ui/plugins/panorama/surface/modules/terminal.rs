use iced::widget::{button, column, container, text};
use iced::{Alignment, Border, Element, Length, Size};

use super::super::{App, Msg, PMsg, fx, wrap};

impl App {
    pub(in crate::ui::plugins::panorama::surface) fn panorama_terminal(
        &self,
        screen: &str,
        size: Size,
    ) -> Element<'_, Msg> {
        let (_, fg, accent) = self.panorama_palette();
        let t = self.cfg.general.panorama.design.text_scale;
        let side = (size.width.min(size.height) * 0.32).clamp(20.0, 80.0);
        let icon = self
            .icon_named("utilities-terminal", side, fg)
            .unwrap_or_else(|| text(">_").size(side * 0.7).color(fg).into());
        let mut content = column![
            icon,
            text(crate::i18n::tr("Ouvrir HyprTerm"))
                .size(15.0 * t)
                .font(self.panorama_font())
                .color(fg),
        ]
        .spacing(6)
        .align_x(Alignment::Center);
        if let Some(e) = &self.panorama.terminal_error {
            content = content.push(text(e).size(12.0 * t).color(crate::ui::tone::warning()));
        }
        self.panorama_feedback(
            button(
                container(content)
                    .center_x(Length::Fill)
                    .center_y(Length::Fill),
            )
            .width(Length::Fill)
            .height(Length::Fill)
            .padding(6)
            .on_press(wrap(PMsg::TerminalOpen(screen.to_string())))
            .style(move |_, st| button::Style {
                background: match st {
                    button::Status::Pressed => Some(fx::alpha(accent, 0.3).into()),
                    button::Status::Hovered => Some(fx::alpha(accent, 0.12).into()),
                    _ => None,
                },
                border: Border::default().rounded(14),
                text_color: fg,
                ..Default::default()
            }),
        )
    }
}
