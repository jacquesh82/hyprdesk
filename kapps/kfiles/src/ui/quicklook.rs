//! Fenêtre du Coup d'œil.

use super::*;
use iced::widget::column;

impl<'a> Ui<'a> {
    pub(super) fn quicklook(self, look: &'a Look) -> El<'a> {
        let Some(browser) = self.app.browsers.get(&look.browser) else {
            return Space::new().into();
        };
        let tab = browser.tab();
        let entry = tab.slot().current();
        let title = entry.map_or_else(|| self.tr_label("Quick Look"), |entry| entry.label.as_str());
        let zoom = |zoom| Action::Peek(PeekAction::Magnify(tab.id, Magnify::Zoom(zoom)));
        // Un document de bureautique (MLG-463) : ses premières pages rendues.
        let document = match &tab.preview {
            Some((_, Ok(Preview::Document { page, pages, .. }))) => Some((*page, *pages)),
            _ => None,
        };
        let mut controls = row![
            self.glyph(
                "left",
                Some(Action::Peek(PeekAction::LookStep(-1))),
                "Previous item",
                false
            ),
            self.glyph(
                "right",
                Some(Action::Peek(PeekAction::LookStep(1))),
                "Next item",
                false
            ),
            Space::new().width(Fill),
        ]
        .spacing(4)
        .align_y(Alignment::Center);
        if tab.magnifies() {
            controls = controls
                .push(self.glyph(
                    "minus",
                    (look.magnifier.zoom > 1.).then(|| zoom(Zoom::Step(-1))),
                    self.hinted("Zoom out", Command::ZoomOut),
                    false,
                ))
                .push(self.control("Fit", zoom(Zoom::Reset)))
                .push(self.glyph(
                    "plus",
                    Some(zoom(Zoom::Step(1))),
                    self.hinted("Zoom in", Command::ZoomIn),
                    false,
                ))
                .push(self.control("Rotate", Action::Peek(PeekAction::Rotate)));
        }
        if document.is_some() || entry.is_some_and(|entry| entry.kind == Kind::Pdf && !entry.link) {
            let page = document.map_or(tab.preview_page, |(page, _)| page);
            let more = document.is_none_or(|(page, pages)| page < pages);
            controls = controls
                .push(self.glyph(
                    "left",
                    (page > 1).then_some(Action::Peek(PeekAction::PreviewPage(-1))),
                    "Previous page",
                    false,
                ))
                .push(self.caption(format!("{} {page}", self.tr_label("Page"))))
                .push(self.glyph(
                    "right",
                    more.then_some(Action::Peek(PeekAction::PreviewPage(1))),
                    "Next page",
                    false,
                ));
        }
        controls = controls.push(self.control("Fullscreen", Action::Peek(PeekAction::Fullscreen)));
        let header = row![
            self.file_icon(entry, 29.),
            column![
                one_line(title, self.size() + 3.),
                self.caption(entry.map_or_else(String::new, |e| {
                    format!("{} · {}", self.lang.kind(e.kind), byte_size(e.size))
                }))
            ]
            .spacing(3)
            .width(Fill),
            self.control("Close", Action::Panel(PanelAction::Dismiss)),
        ]
        .spacing(10)
        .align_y(Alignment::Center)
        .padding([9, 12]);
        self.panel(
            column![
                header,
                self.rule(),
                self.wheel_zoom(
                    self.preview(tab, Some(&look.magnifier), look.turns),
                    look.ctrl && tab.magnifies(),
                    move |delta| zoom(Zoom::Wheel(delta)),
                ),
                self.rule(),
                controls.padding([5, 9])
            ]
            .height(Fill),
            self.design.surface,
            13.,
        )
        .width(Fill)
        .height(Fill)
        .into()
    }
}
