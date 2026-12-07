//! Réglages.

use super::*;
use iced::widget::column;

impl<'a> Ui<'a> {
    pub(super) fn settings(self) -> El<'a> {
        let settings = &self.app.settings;
        let custom = settings.layout != crate::layout::Layout::default();
        let mut appearances = row![].spacing(5);
        for appearance in [Appearance::Hyprdesk, Appearance::Dark, Appearance::Light] {
            appearances = appearances.push(self.button(
                self.body(self.lang.appearance(appearance)),
                Some(Action::Appearance(appearance)),
                settings.appearance == appearance,
            ));
        }
        let mut modes = row![].spacing(5);
        for mode in Mode::ALL {
            modes = modes.push(self.button(
                self.body(self.lang.mode(mode)),
                Some(Action::DefaultMode(mode)),
                settings.default_mode == mode,
            ));
        }
        // Jeu de raccourcis (MLG-559), et ses touches principales sous les
        // boutons : le choix se voit avant d'être essayé.
        let mut keymaps = row![].spacing(5);
        for keymap in crate::keymap::Keymap::ALL {
            keymaps = keymaps.push(self.button(
                self.body(keymap.name(self.lang)),
                Some(Action::Keymap(keymap)),
                settings.keymap == keymap,
            ));
        }
        let summary = [
            ("Parent folder", Command::Parent),
            ("Back", Command::Back),
            ("Open", Command::Open),
            ("Rename", Command::Rename),
            ("Move to Trash", Command::Trash),
            ("Get Info", Command::Properties),
        ]
        .into_iter()
        .filter_map(|(label, command)| {
            let colon = if self.lang.french() { " : " } else { ": " };
            Some(format!(
                "{}{colon}{}",
                self.tr_label(label),
                self.keys(command)?
            ))
        })
        .collect::<Vec<_>>()
        .join(" · ");
        let setting = |label, range, value, action: fn(f32) -> Action| {
            column![
                row![
                    self.caption(self.tr_label(label)),
                    Space::new().width(Fill),
                    self.caption(format!("{value:.0} px"))
                ],
                slider(range, value, move |value| self.act(action(value))).step(1_f32),
            ]
            .spacing(6)
        };
        column![
            self.caption(self.tr_label("Appearance")),
            appearances,
            self.caption(self.tr_label("Default view")),
            modes.wrap(),
            self.caption(self.tr_label("Keyboard shortcuts")),
            keymaps.wrap(),
            self.caption(summary).wrapping(text::Wrapping::WordOrGlyph),
            self.rule(),
            // Recomposer la fenêtre par glisser-déposer (MLG-563).
            self.caption(self.tr_label("Window layout")),
            row![
                self.button(
                    row![
                        glyph("layout", 15., self.design.accent),
                        self.body(self.tr_label("Arrange blocks…")),
                    ]
                    .spacing(7)
                    .align_y(Alignment::Center),
                    Some(Action::Arrange(true)),
                    true
                ),
                self.button(
                    self.body(self.tr_label("Reset layout")).color(if custom {
                        self.design.ink
                    } else {
                        self.design.muted
                    }),
                    custom.then_some(Action::ArrangeReset),
                    false
                ),
            ]
            .spacing(7),
            self.rule(),
            setting(
                "Icon size",
                32. ..=128.,
                settings.icon_size,
                Action::IconSize
            ),
            setting(
                "Text size",
                12. ..=22.,
                settings.text_size,
                Action::TextSize
            ),
            setting(
                "Sidebar width",
                140. ..=420.,
                settings.sidebar_width,
                Action::SidebarWidth
            ),
            setting(
                "Inspector width",
                180. ..=440.,
                settings.inspector_width,
                Action::InspectorWidth
            ),
            self.rule(),
            self.rule(),
            row![
                self.control("Plugins", Action::Plugins),
                self.control("Guided tour", Action::Tour)
            ]
            .spacing(7),
            toggler(settings.restore_session)
                .label(self.tr_label("Restore session"))
                .on_toggle(move |value| self.act(Action::RestoreSession(value)))
                .text_size(self.size()),
            toggler(settings.preview_hex)
                .label(self.tr_label("Show unknown binary files in hexadecimal"))
                .on_toggle(move |value| self.act(Action::PreviewHex(value)))
                .text_size(self.size()),
        ]
        .spacing(12)
        .into()
    }
}
