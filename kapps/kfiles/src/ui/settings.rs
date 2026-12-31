//! Réglages.

use super::*;
use crate::behavior::Profile;
use iced::widget::column;

impl<'a> Ui<'a> {
    pub(super) fn settings(self) -> El<'a> {
        let settings = &self.app.settings;
        let custom = settings.layout != settings.behavior.preset().layout;
        let mut appearances = row![].spacing(5);
        for appearance in [Appearance::Hyprdesk, Appearance::Dark, Appearance::Light] {
            appearances = appearances.push(self.button(
                self.body(self.lang.appearance(appearance)),
                Some(Action::Pref(PrefAction::Appearance(appearance))),
                settings.appearance == appearance,
            ));
        }
        // Profil de comportement (MLG-647) : chaque carte dit ce qu'il pose,
        // retouches comprises.
        let follows = settings.behavior_follows_desktop;
        let published = self
            .app
            .desktop
            .preferences
            .as_ref()
            .is_some_and(|d| d.window_profile.is_some());
        // « Comme le bureau » (MLG-648), avec le profil que cela donne.
        let as_desktop = self
            .panel(
                self.button(
                    column![
                        row![
                            self.body(self.tr_label("Same as the desktop"))
                                .font(self.design.typography.title),
                            Space::new().width(Fill),
                            self.caption(format!(
                                "{} {}",
                                self.tr_label("Now:"),
                                Profile::of_desktop(self.app.desktop.preferences.as_ref()).label()
                            )),
                        ]
                        .align_y(Alignment::Center),
                        self.caption(self.tr_label(if published {
                            "Changes with Settings → Windows → Style in hyprdesk."
                        } else {
                            "hyprdesk does not give its window profile: the hyprdesk profile is used."
                        }))
                        .wrapping(text::Wrapping::WordOrGlyph),
                    ]
                    .spacing(3)
                    .width(Fill),
                    Some(Action::Pref(PrefAction::BehaviorDesktop)),
                    follows,
                )
                .width(Fill),
                Color::TRANSPARENT,
                7.,
            )
            .width(Fill);
        let mut behaviors = row![].spacing(7);
        for profile in Profile::ALL {
            let prefs = settings.behavior_prefs(profile);
            let colon = if self.lang.french() { " : " } else { ": " };
            let path = if prefs.path_on_top() {
                "at the top"
            } else {
                "at the bottom"
            };
            let mut card = column![
                self.body(profile.label())
                    .font(self.design.typography.title),
                self.caption(format!(
                    "{}{colon}{}",
                    self.tr_label("Keys"),
                    prefs.keymap.name(self.lang)
                )),
                self.caption(format!(
                    "{}{colon}{}",
                    self.tr_label("View"),
                    self.lang.mode(prefs.default_mode)
                )),
                self.caption(format!(
                    "{}{colon}{}",
                    self.tr_label("Path"),
                    self.tr_label(path)
                )),
            ]
            .spacing(3)
            .width(Fill);
            if settings.behavior_edited(profile) {
                card = card.push(
                    self.caption(self.tr_label("With your changes"))
                        .color(self.design.accent),
                );
            }
            // Un bord même sans être choisie : trois cartes, pas trois textes.
            behaviors = behaviors.push(
                self.panel(
                    self.button(
                        card,
                        Some(Action::Pref(PrefAction::Behavior(profile))),
                        settings.behavior == profile && !follows,
                    )
                    .width(Fill),
                    Color::TRANSPARENT,
                    7.,
                )
                .width(Fill),
            );
        }
        let edited = settings.behavior_edited(settings.behavior);
        let kept = self.app.views.len();
        let mut modes = row![].spacing(5);
        for mode in Mode::ALL {
            modes = modes.push(self.button(
                self.body(self.lang.mode(mode)),
                Some(Action::Pref(PrefAction::DefaultMode(mode))),
                settings.default_mode == mode,
            ));
        }
        // Jeu de raccourcis (MLG-559), et ses touches principales sous les
        // boutons : le choix se voit avant d'être essayé.
        let mut keymaps = row![].spacing(5);
        for keymap in crate::keymap::Keymap::ALL {
            keymaps = keymaps.push(self.button(
                self.body(keymap.name(self.lang)),
                Some(Action::Pref(PrefAction::Keymap(keymap))),
                settings.keymap == keymap,
            ));
        }
        let summary = [
            ("Parent folder", Command::Parent),
            ("Home folder", Command::Home),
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
            row![
                self.caption(self.tr_label("Behavior")),
                Space::new().width(Fill),
                self.button(
                    self.caption(self.tr_label("Restore this profile"))
                        .color(if edited {
                            self.design.ink
                        } else {
                            self.design.muted
                        }),
                    edited.then_some(Action::Pref(PrefAction::BehaviorReset)),
                    false
                ),
            ]
            .align_y(Alignment::Center),
            as_desktop,
            behaviors,
            self.caption(self.tr_label(
                "The view, shortcuts and layout below belong to the chosen profile; each profile keeps its own."
            ))
            .wrapping(text::Wrapping::WordOrGlyph),
            self.caption(self.tr_label("Default view")),
            modes.wrap(),
            toggler(settings.remember_views)
                .label(self.tr_label("Remember the view of each folder"))
                .on_toggle(move |value| self.act(Action::Pref(PrefAction::RememberViews(value))))
                .text_size(self.size()),
            row![
                self.caption(self.tr_label(
                    "Icons or list, sort order and icon size, as you last set them in the folder. Other folders use the default view."
                ))
                .wrapping(text::Wrapping::WordOrGlyph)
                .width(Fill),
                self.button(
                    self.caption(format!("{} ({kept})", self.tr_label("Forget views")))
                        .color(if kept > 0 {
                            self.design.ink
                        } else {
                            self.design.muted
                        }),
                    (kept > 0).then_some(Action::Pref(PrefAction::ForgetViews)),
                    false
                ),
            ]
            .spacing(7)
            .align_y(Alignment::Center),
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
                    Some(Action::Shell(ShellAction::Arrange(true))),
                    true
                ),
                self.button(
                    self.body(self.tr_label("Reset layout")).color(if custom {
                        self.design.ink
                    } else {
                        self.design.muted
                    }),
                    custom.then_some(Action::Shell(ShellAction::ArrangeReset)),
                    false
                ),
            ]
            .spacing(7),
            self.rule(),
            setting("Icon size", crate::zoom::ICON, settings.icon_size, |v| {
                Action::Pref(PrefAction::IconSize(v))
            }),
            setting(
                "Icon size in lists",
                crate::zoom::ROW,
                settings.row_size,
                |v| Action::Pref(PrefAction::RowSize(v))
            ),
            setting("Text size", 12. ..=22., settings.text_size, |v| {
                Action::Pref(PrefAction::TextSize(v))
            }),
            setting("Sidebar width", 140. ..=420., settings.sidebar_width, |v| {
                Action::Pref(PrefAction::SidebarWidth(v))
            }),
            setting(
                "Inspector width",
                180. ..=440.,
                settings.inspector_width,
                |v| Action::Pref(PrefAction::InspectorWidth(v))
            ),
            self.rule(),
            self.rule(),
            row![
                self.control("Plugins", Action::Service(ServiceAction::Plugins)),
                self.control("Guided tour", Action::Panel(PanelAction::Tour))
            ]
            .spacing(7),
            toggler(settings.restore_session)
                .label(self.tr_label("Restore session"))
                .on_toggle(move |value| self.act(Action::Pref(PrefAction::RestoreSession(value))))
                .text_size(self.size()),
            toggler(settings.preview_hex)
                .label(self.tr_label("Show unknown binary files in hexadecimal"))
                .on_toggle(move |value| self.act(Action::Pref(PrefAction::PreviewHex(value))))
                .text_size(self.size()),
        ]
        .spacing(12)
        // La barre de défilement passe par-dessus le contenu.
        .padding(iced::Padding::ZERO.right(14))
        .into()
    }
}
