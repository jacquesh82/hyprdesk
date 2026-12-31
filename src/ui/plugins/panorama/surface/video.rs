//! Profil Vidéo : les commandes du lecteur à gauche, les plateformes au milieu
//! tant que rien ne joue, l'envoi depuis le téléphone ou la lecture en cours à
//! droite. La fenêtre vidéo elle-même est tenue par `panes`.

use std::time::Duration;

use iced::widget::{Space, button, column, container, image, row, scrollable, stack, text};
use iced::{Alignment, Border, Color, Element, Length, Size, Task};

use super::{App, Msg, PMsg, fx, panes, touch, wrap};
use crate::panorama::config::Source;

/// Le code du téléphone donne la main sur le lecteur : il ne reste pas affiché.
pub(super) const CODE_SHOWN: Duration = Duration::from_secs(180);

/// Colonnes et rangées de `n` tuiles dans `w` × `h` : des tuiles proches du
/// carré, le moins de cases vides possible.
pub(super) fn tiling(n: usize, w: f32, h: f32, gap: f32) -> (usize, usize) {
    let n = n.max(1);
    (1..=n)
        .map(|cols| {
            let rows = n.div_ceil(cols);
            let cw = (w - gap * (cols - 1) as f32).max(1.0) / cols as f32;
            let ch = (h - gap * (rows - 1) as f32).max(1.0) / rows as f32;
            let empty = (cols * rows - n) as f32 / n as f32;
            ((cw / ch).ln().abs() + empty, cols, rows)
        })
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map_or((1, 1), |(_, c, r)| (c, r))
}

impl App {
    /// Le volume se règle sur un écran Panorama : il se relit comme pour la
    /// barre.
    pub(in crate::ui) fn panorama_volume_shown(&self) -> bool {
        matches!(
            self.cfg.general.panorama.design.shortcut_profile.as_str(),
            "video" | "audio"
        ) && !self.panorama_asleep()
            && self.panorama_surfs().iter().any(|s| {
                !self.panorama.hidden.contains(&s.key)
                    && self
                        .panorama_geo(s)
                        .panes
                        .iter()
                        .any(|p| p.widget == "shortcuts")
            })
    }

    pub(super) fn panorama_video_update(&mut self, m: PMsg) -> Task<Msg> {
        self.panorama.last_press = Some(std::time::Instant::now());
        match m {
            // Régler le volume rend aussi le son.
            PMsg::Volume(v) => {
                let unmute = match self.volume.as_mut() {
                    Some((_, muted)) if *muted => {
                        *muted = false;
                        self.volume_action(vec![
                            "set-mute".into(),
                            "@DEFAULT_AUDIO_SINK@".into(),
                            "0".into(),
                        ])
                    }
                    _ => Task::none(),
                };
                Task::batch([unmute, Task::done(Msg::VolumeSet(v))])
            }
            PMsg::SourceAdd => {
                self.panorama.sources_kind =
                    if self.cfg.general.panorama.design.shortcut_profile == "audio" {
                        "music"
                    } else {
                        "video"
                    };
                Task::done(Msg::Control(crate::control::Command::Settings(
                    "panorama".into(),
                )))
            }
            _ => Task::none(),
        }
    }

    /// Icône d'une source, ou son initiale en attendant qu'elle en ait une.
    pub(super) fn panorama_source_face<'a>(&self, src: &Source, side: f32) -> Element<'a, Msg> {
        let (_, fg, accent) = self.panorama_palette();
        (!src.icon.is_empty())
            .then(|| self.icon_named(&src.icon, side, fg))
            .flatten()
            .unwrap_or_else(|| {
                let letter = src
                    .name
                    .chars()
                    .find(|c| c.is_alphanumeric())
                    .map_or_else(|| "•".into(), |c| c.to_uppercase().to_string());
                container(text(letter).size(side * 0.55).color(fg))
                    .center_x(side)
                    .center_y(side)
                    .style(move |_| container::Style {
                        background: Some(fx::alpha(accent, 0.3).into()),
                        border: Border::default().rounded(side * 0.24),
                        ..Default::default()
                    })
                    .into()
            })
    }

    /// Commandes des profils Vidéo et Musique dans `room` : reculer (ou
    /// précédent), lire, avancer (ou suivant) ; le volume en curseur ; suivant
    /// ou micro, et côte à côte ; en Vidéo, celles du navigateur ramenées ici.
    /// Rien si la place manque (la grille de touches la remplace).
    pub(super) fn panorama_player_keys<'a>(
        &'a self,
        room: Size,
        gap: f32,
        target: f32,
    ) -> Option<Element<'a, Msg>> {
        let u = (room.height / 520.0).clamp(0.6, 1.4);
        let mut volume_h = (88.0 * u).max(target);
        let mut pair_h = (120.0 * u).max(target);
        let audio = self.cfg.general.panorama.design.shortcut_profile == "audio";
        let switch_h = target;
        let mut transport_h = room.height - volume_h - pair_h - 2.0 * gap;
        if !audio {
            transport_h -= switch_h + gap;
        }
        // Bloc tout en hauteur (portrait) : la place se partage, au lieu
        // d'étirer la seule première rangée.
        let spare = transport_h - 0.6 * room.width;
        if spare > 0.0 {
            transport_h -= 0.6 * spare;
            volume_h += 0.2 * spare;
            pair_h += 0.4 * spare;
        }
        if transport_h < target * 1.2 || room.width < target * 4.5 {
            return None;
        }
        let d = &self.cfg.general.panorama.design;
        let (_, fg, _) = self.panorama_palette();
        let list = d.active_shortcuts();
        let font = self.panorama_font();
        // Une touche du profil, reconnue à sa commande : son rang la lance.
        let key = |command: &str, size: f32, width: u16, main: bool| -> Option<Element<'a, Msg>> {
            let i = list.iter().position(|s| s.command == command)?;
            let playing = main
                && (self.panorama.media.as_ref().is_some_and(|m| m.playing)
                    || (self.panorama.radio.is_some() && !self.panorama.radio_paused));
            let (icon, label) = if playing {
                (
                    "media-playback-pause-symbolic".to_string(),
                    crate::i18n::tr("Pause").to_string(),
                )
            } else {
                (list[i].icon.clone(), list[i].name.clone())
            };
            let label_px = (if main { 24.0 } else { 20.0 } * u * d.text_scale).clamp(12.0, 28.0);
            Some(self.panorama_wide_key(
                move |ink| {
                    column![
                        crate::ui::icons::glyph(icon.trim_end_matches("-symbolic"), size * u, ink)
                            .unwrap_or_else(|| Space::new().into()),
                        text(label.clone())
                            .size(label_px)
                            .font(font)
                            .color(ink)
                            .wrapping(text::Wrapping::None),
                    ]
                    .spacing(10.0 * u)
                    .align_x(Alignment::Center)
                    .into()
                },
                (Length::FillPortion(width), Length::Fill),
                main,
                wrap(PMsg::Shortcut(i)),
            ))
        };
        let (back, on, first) = if audio {
            (
                "hyprdesk media previous",
                "hyprdesk media next",
                "hyprdesk osd mic toggle",
            )
        } else {
            (
                "hyprdesk media seek -10",
                "hyprdesk media seek +10",
                "hyprdesk media next",
            )
        };
        let transport = row![]
            .push(key(back, 52.0, 2, false))
            .push(key("hyprdesk media play-pause", 72.0, 3, true))
            .push(key(on, 52.0, 2, false))
            .spacing(gap)
            .height(transport_h);
        let pair = row![]
            .push(key(first, 40.0, 1, false))
            .push(key("hyprdesk panorama split", 40.0, 1, false))
            .spacing(gap)
            .height(pair_h);

        let (level, muted) = self.volume.unwrap_or((0.0, false));
        let mute = self.panorama_wide_key(
            |ink| {
                crate::ui::icons::glyph(
                    if muted || level <= 0.0 {
                        "audio-volume-muted"
                    } else {
                        "audio-volume-high"
                    },
                    40.0 * u,
                    ink,
                )
                .unwrap_or_else(|| Space::new().into())
            },
            (volume_h.into(), Length::Fill),
            false,
            Msg::VolumeMute,
        );
        let volume = row![mute, self.panorama_volume(volume_h, 22.0 * u)]
            .spacing(gap)
            .height(volume_h);

        let keys = column![transport, volume, pair]
            .spacing(gap)
            .height(Length::Fill);
        if audio {
            return Some(keys.into());
        }
        let relocate = crate::panorama::capture::relocate(&self.cfg);
        let line = row![
            button(
                container(
                    text(crate::i18n::tr(
                        "Ramener ici les vidéos en PiP ou plein écran",
                    ))
                    .size((20.0 * u * d.text_scale).clamp(12.0, 24.0))
                    .font(font)
                    .color(fg),
                )
                .center_y(Length::Fill),
            )
            .width(Length::Fill)
            .height(Length::Fill)
            .padding([0, 10])
            .on_press(wrap(PMsg::NoRelocate(relocate)))
            .style(|_, _| button::Style::default()),
            touch::reach(
                self.panorama_switch(relocate, 40.0 * u, |on| { wrap(PMsg::NoRelocate(!on)) }),
                switch_h
            ),
            Space::new().width(10.0),
        ]
        .align_y(Alignment::Center)
        .height(switch_h);
        Some(keys.push(line).into())
    }

    /// Volume : la barre entière se tire, son niveau écrit dessus.
    fn panorama_volume<'a>(&self, height: f32, size: f32) -> Element<'a, Msg> {
        use iced::widget::slider::{self, HandleShape, Rail};
        let d = &self.cfg.general.panorama.design;
        let (_, fg, accent) = self.panorama_palette();
        let radius = d.radius;
        let (level, muted) = self.volume.unwrap_or((0.0, false));
        let at = if muted { 0.0 } else { level.clamp(0.0, 1.0) };
        let bar = iced::widget::slider(0.0..=1.0f32, at, |v| wrap(PMsg::Volume(v)))
            .step(0.01f32)
            .height(height)
            .width(Length::Fill)
            .style(move |_, _| slider::Style {
                rail: Rail {
                    backgrounds: (fx::alpha(accent, 0.4).into(), fx::alpha(fg, 0.08).into()),
                    width: height,
                    border: Border::default().rounded(radius.min(height / 2.0)),
                },
                handle: slider::Handle {
                    shape: HandleShape::Rectangle {
                        width: 6,
                        border_radius: 3.0.into(),
                    },
                    background: accent.into(),
                    border_width: 0.0,
                    border_color: Color::TRANSPARENT,
                },
            });
        let label = |s: String| {
            text(s)
                .size((size * d.text_scale).clamp(12.0, 26.0))
                .font(self.panorama_font())
                .color(fg)
                .wrapping(text::Wrapping::None)
        };
        let words = row![
            label(crate::i18n::tr("Volume").to_string()),
            Space::new().width(Length::Fill),
            label(match self.volume {
                None => "—".into(),
                Some(_) if muted => crate::i18n::tr("Muet").to_string(),
                Some((v, _)) => format!("{:.0} %", v * 100.0),
            }),
        ];
        stack![
            bar,
            container(words).padding([0, 22]).center_y(Length::Fill)
        ]
        .width(Length::Fill)
        .height(height)
        .into()
    }

    /// Plateformes en grandes tuiles sur toute la zone du lecteur, la dernière
    /// pour en ajouter. `across` : la zone prend la largeur de l'écran
    /// (portrait), ses marges sont alors sur les côtés.
    pub(super) fn panorama_platforms<'a>(
        &'a self,
        area: Size,
        target: f32,
        across: bool,
        error: Option<&'a str>,
    ) -> Element<'a, Msg> {
        let d = &self.cfg.general.panorama.design;
        let (bg, fg, accent) = self.panorama_palette();
        let gap = d.gap;
        // Le lecteur va d'un bord à l'autre de l'écran ; les tuiles, elles,
        // s'alignent sur les colonnes voisines et laissent les points de pages.
        let edge = d.padding + gap / 2.0;
        let (side, edge, bottom) = if across {
            (edge, 0.0, 0.0)
        } else {
            (0.0, edge, edge.max(38.0))
        };
        let notice = if error.is_some() { target } else { 0.0 };
        let (w, h) = (
            (area.width - 2.0 * side).max(1.0),
            (area.height - edge - bottom - notice).max(1.0),
        );
        let sources = self.panorama_sources();
        let n = sources.len() + 1;
        let (cols, rows) = tiling(n, w, h, gap);
        let tw = (w - gap * (cols - 1) as f32) / cols as f32;
        // Plus de plateformes que de place : la grille défile.
        let th = ((h - gap * (rows - 1) as f32) / rows as f32).max(target * 1.8);
        let icon = (tw * 0.5).min(th * 0.46);
        let name_px = (th * 0.13).min(tw * 0.09).clamp(14.0, 30.0);
        let tile = |face: Element<'a, Msg>, name: String, bare: bool, press: Msg| {
            let radius = d.radius;
            let fill = 0.5 + 0.5 * d.card_opacity;
            self.panorama_feedback(
                button(
                    container(
                        column![
                            face,
                            text(name)
                                .size(name_px)
                                .font(iced::Font {
                                    weight: iced::font::Weight::Medium,
                                    ..self.panorama_font()
                                })
                                .color(if bare { fx::alpha(fg, 0.82) } else { fg })
                                .align_x(Alignment::Center),
                        ]
                        .spacing(th * 0.07)
                        .align_x(Alignment::Center),
                    )
                    .center_x(Length::Fill)
                    .center_y(Length::Fill),
                )
                .width(tw)
                .height(th)
                .padding(8)
                .on_press(press)
                .style(move |_, st| {
                    let hot = matches!(st, button::Status::Hovered | button::Status::Pressed);
                    button::Style {
                        background: (!bare || hot).then(|| {
                            crate::ui::design::mix(
                                fx::alpha(bg, fill),
                                fx::alpha(accent, 0.6),
                                if hot { 0.35 } else { 0.0 },
                            )
                            .into()
                        }),
                        border: Border {
                            radius: radius.into(),
                            width: 1.0,
                            color: fx::alpha(if hot { accent } else { fg }, 0.24),
                        },
                        text_color: fg,
                        ..Default::default()
                    }
                }),
            )
        };
        let mut tiles: Vec<Element<'a, Msg>> = sources
            .iter()
            .enumerate()
            .map(|(i, src)| {
                tile(
                    self.panorama_source_face(src, icon),
                    src.name.clone(),
                    false,
                    wrap(PMsg::VideoOpen(i)),
                )
            })
            .collect();
        tiles.push(tile(
            crate::ui::icons::glyph("list-add", icon * 0.5, fx::alpha(fg, 0.82))
                .unwrap_or_else(|| Space::new().into()),
            crate::i18n::tr(if d.shortcut_profile == "audio" {
                "Ajouter un service"
            } else {
                "Ajouter une plateforme"
            })
            .to_string(),
            true,
            wrap(PMsg::SourceAdd),
        ));
        let mut grid = column![].spacing(gap);
        let mut line = row![].spacing(gap);
        for (i, t) in tiles.into_iter().enumerate() {
            line = line.push(t);
            if (i + 1) % cols == 0 {
                grid = grid.push(line);
                line = row![].spacing(gap);
            }
        }
        if !n.is_multiple_of(cols) {
            grid = grid.push(line);
        }
        let mut page = column![Space::new().height(edge)];
        if let Some(e) = error {
            page = page.push(
                container(
                    text(e)
                        .size(crate::ui::tokens::ts(15.0))
                        .font(self.panorama_font())
                        .color(crate::ui::tone::warning()),
                )
                .height(notice)
                .center_y(notice),
            );
        }
        page.push(scrollable(grid).height(h))
            .padding([0.0, side])
            .width(area.width)
            .height(area.height)
            .into()
    }

    /// Colonne de droite du profil Vidéo : la lecture en cours et les autres
    /// plateformes, ou comment envoyer une vidéo ici.
    pub(super) fn panorama_video_column<'a>(&'a self, size: Size, target: f32) -> Element<'a, Msg> {
        let p = &self.panorama;
        // Une ouverture manquée laisse les plateformes au milieu.
        let failed = p
            .video
            .as_ref()
            .is_some_and(|v| v.error.is_some() && v.address.is_none());
        let playing = (p.video.is_some() && !failed) || p.radio.is_some();
        if !playing || p.cast_card {
            self.panorama_phone(size, playing)
        } else {
            self.panorama_video_playing(size, target)
        }
    }

    fn panorama_video_playing<'a>(&'a self, size: Size, target: f32) -> Element<'a, Msg> {
        let d = &self.cfg.general.panorama.design;
        let (_, fg, _) = self.panorama_palette();
        let font = self.panorama_font();
        let u = (size.height / 680.0).clamp(0.6, 1.4);
        let gap = d.gap;
        let px = move |v: f32| (v * u * d.text_scale).clamp(12.0, 34.0);
        let name = self
            .panorama
            .video
            .as_ref()
            .map(|v| v.name.clone())
            .or_else(|| self.panorama.radio.as_ref().map(|r| r.0.clone()))
            .unwrap_or_default();
        let current = self
            .panorama_current_source()
            .cloned()
            .unwrap_or_else(|| Source {
                name: name.clone(),
                ..Default::default()
            });
        // Colonne étroite : des libellés sans icône, une plateforme par rangée.
        let narrow = size.width < 340.0;
        let head_h = 88.0 * u;
        let key_h = (80.0 * u).max(target);
        let head = row![
            self.panorama_source_face(&current, 72.0 * u),
            container(
                text(name.clone())
                    .size(px(30.0))
                    .font(iced::Font {
                        weight: iced::font::Weight::Semibold,
                        ..font
                    })
                    .color(fg)
                    .wrapping(text::Wrapping::None)
            )
            .width(Length::Fill)
            .clip(true),
        ]
        .spacing(18.0 * u)
        .align_y(Alignment::Center)
        .padding([0.0, 8.0 * u])
        .height(head_h);
        let label = move |icon: &'static str, s: &'static str| {
            move |ink: Color| -> Element<'a, Msg> {
                row![
                    (!narrow)
                        .then(|| crate::ui::icons::glyph(icon, 34.0 * u, ink))
                        .flatten(),
                    text(crate::i18n::tr(s))
                        .size(px(22.0))
                        .font(font)
                        .color(ink)
                        .align_x(Alignment::Center),
                ]
                .spacing(14.0 * u)
                .align_y(Alignment::Center)
                .into()
            }
        };
        let mut actions = row![].spacing(gap).height(key_h);
        // Mode Cinéma : une fois la fenêtre à l'écran.
        if self
            .panorama
            .video
            .as_ref()
            .is_some_and(|v| v.address.is_some())
        {
            let busy = self.panorama.cinema_busy;
            actions = actions.push(self.panorama_wide_key(
                label(
                    "view-fullscreen",
                    if busy { "Mesure…" } else { "Mode Cinéma" },
                ),
                (Length::FillPortion(7), Length::Fill),
                false,
                if busy {
                    Msg::Noop
                } else {
                    wrap(PMsg::Cinema(true))
                },
            ));
        }
        actions = actions.push(self.panorama_wide_key(
            label("window-close", "Fermer"),
            (Length::FillPortion(5), Length::Fill),
            false,
            wrap(PMsg::VideoClose),
        ));

        // Les autres plateformes, deux par rangée, sur ce qui reste.
        let others: Vec<(usize, Source)> = self
            .panorama_sources()
            .into_iter()
            .enumerate()
            .filter(|(_, s)| s.name != name)
            .collect();
        let pad = 12.0;
        // Les points de pages passent sous cette colonne pendant la lecture.
        let bottom = touch::PAGER.max(pad);
        let left = Size::new(
            size.width - 2.0 * pad,
            size.height - pad - bottom - head_h - 2.0 * key_h - 3.0 * gap,
        );
        let grid = self.panorama_source_grid(others, left, target, u, None);
        column![
            head,
            actions,
            grid,
            self.panorama_wide_key(
                label("smartphone", "Envoyer depuis le téléphone"),
                (Length::Fill, key_h.into()),
                false,
                wrap(PMsg::CastCard(true)),
            ),
        ]
        .spacing(gap)
        .padding(iced::Padding {
            top: pad,
            left: pad,
            right: pad,
            bottom,
        })
        .into()
    }

    /// Sources en touches larges dans `area` : deux par rangée, une seule en
    /// colonne étroite, `playing` à l'accent ; la grille défile si elles sont
    /// trop nombreuses.
    pub(super) fn panorama_source_grid<'a>(
        &'a self,
        sources: Vec<(usize, Source)>,
        area: Size,
        target: f32,
        u: f32,
        playing: Option<&str>,
    ) -> Element<'a, Msg> {
        let d = &self.cfg.general.panorama.design;
        let gap = d.gap;
        let font = self.panorama_font();
        let px = (22.0 * u * d.text_scale).clamp(12.0, 34.0);
        let cols = if area.width < 316.0 { 1 } else { 2 };
        let rows = sources.len().div_ceil(cols).max(1);
        let tw = (area.width - gap * (cols - 1) as f32) / cols as f32;
        let th = ((area.height - gap * (rows - 1) as f32) / rows as f32).clamp(target, 180.0 * u);
        let icon = (th * 0.55).min(76.0 * u);
        let mut grid = column![].spacing(gap);
        for pair in sources.chunks(cols) {
            let mut line = row![].spacing(gap);
            for (i, src) in pair {
                let src = src.clone();
                let on = playing == Some(src.name.as_str());
                line = line.push(self.panorama_wide_key(
                    |ink| {
                        row![
                            self.panorama_source_face(&src, icon),
                            text(src.name.clone())
                                .size(px)
                                .font(font)
                                .color(ink)
                                .width(Length::Fill),
                        ]
                        .spacing(16.0 * u)
                        .padding([0.0, 16.0 * u])
                        .align_y(Alignment::Center)
                        .into()
                    },
                    (tw.into(), th.into()),
                    on,
                    wrap(PMsg::VideoOpen(*i)),
                ));
            }
            grid = grid.push(line);
        }
        scrollable(grid).height(Length::Fill).into()
    }

    /// Envoyer une vidéo ici : le code du téléphone, montré seulement après un
    /// appui, puis la voie du navigateur. `back` : une lecture attend derrière.
    fn panorama_phone<'a>(&'a self, size: Size, back: bool) -> Element<'a, Msg> {
        let d = &self.cfg.general.panorama.design;
        let (_, fg, _) = self.panorama_palette();
        let font = self.panorama_font();
        let u = (size.height / 680.0)
            .min(size.width / 520.0)
            .clamp(0.6, 1.4);
        let px = move |v: f32| (v * u * d.text_scale).clamp(12.0, 34.0);
        let dim = fx::alpha(fg, 0.86);
        let bold = iced::Font {
            weight: iced::font::Weight::Semibold,
            ..font
        };
        let note = move |s: String, c: Color| text(s).size(px(20.0)).font(font).color(c);
        let glyph = move |name: &str, ink: Color| {
            crate::ui::icons::glyph(name, 38.0 * u, ink).unwrap_or_else(|| Space::new().into())
        };
        let on = crate::panorama::cast::enabled(&self.cfg);
        let shown = on && self.panorama.cast_card;
        let gap = 16.0 * u;
        let mut col = column![
            row![
                glyph("smartphone", fg),
                text(crate::i18n::tr("Depuis le téléphone"))
                    .size(px(28.0))
                    .font(bold)
                    .color(fg),
            ]
            .spacing(gap)
            .align_y(Alignment::Center),
        ]
        .spacing(gap)
        .height(Length::Fill);
        let fill = || Space::new().height(Length::Fill);
        if !on {
            col = col.push(fill()).push(note(
                crate::i18n::tr("Cast coupé : Réglages → Plugins → Modules → Zone vidéo.")
                    .to_string(),
                crate::ui::tone::warning(),
            ));
        } else if let Some((url, code)) = shown.then(panes::cast_qr).flatten() {
            let side = (264.0 * u).min(size.width * 0.6);
            col = col
                .push(
                    container(
                        container(image(code).width(side).height(side))
                            .padding(16.0 * u)
                            .style(move |_| container::Style {
                                background: Some(Color::WHITE.into()),
                                border: Border::default().rounded(18.0 * u),
                                ..Default::default()
                            }),
                    )
                    .center_x(Length::Fill),
                )
                .push(note(
                    crate::i18n::tr(
                        "Scannez-le, puis partagez une vidéo depuis Disney+, HBO Max… Sur YouTube, \
                         passez par l'icône cast.",
                    )
                    .to_string(),
                    dim,
                ))
                .push(
                    text(url)
                        .size(px(14.0))
                        .font(font)
                        .color(fx::alpha(fg, 0.6)),
                );
        } else if shown {
            col = col.push(fill()).push(note(
                crate::i18n::tr("Aucun réseau local : le téléphone ne peut pas joindre le bureau.")
                    .to_string(),
                crate::ui::tone::warning(),
            ));
        } else {
            col = col
                .push(fill())
                .push(note(
                    crate::i18n::tr(
                        "Un code à scanner fait du téléphone une télécommande, et ouvre ici les \
                         vidéos qu'il partage.",
                    )
                    .to_string(),
                    dim,
                ))
                .push(self.panorama_wide_key(
                    move |ink| {
                        text(crate::i18n::tr("Afficher le code"))
                            .size(px(24.0))
                            .font(bold)
                            .color(ink)
                            .into()
                    },
                    (Length::Fill, (88.0 * u).into()),
                    true,
                    wrap(PMsg::CastCard(true)),
                ))
                .push(note(
                    crate::tr!(
                        "Sur YouTube, l'icône cast suffit. Nom à choisir : {name}.",
                        name = crate::panorama::cast::device_name()
                    ),
                    dim,
                ));
        }
        if on && let Some(e) = crate::panorama::cast::problem() {
            col = col.push(note(e, crate::ui::tone::warning()));
        }
        col = col.push(fill());
        if self.panorama.cast_card {
            let label = if back { "Retour" } else { "Masquer le code" };
            col = col.push(self.panorama_wide_key(
                move |ink| {
                    text(crate::i18n::tr(label))
                        .size(px(22.0))
                        .font(font)
                        .color(ink)
                        .into()
                },
                (Length::Fill, (72.0 * u).into()),
                false,
                wrap(PMsg::CastCard(false)),
            ));
        } else if size.height >= 460.0 || size.width >= 420.0 {
            let line = fx::alpha(fg, 0.16);
            col = col
                .push(
                    container(Space::new())
                        .width(Length::Fill)
                        .height(1.0)
                        .style(move |_| container::Style {
                            background: Some(line.into()),
                            ..Default::default()
                        }),
                )
                .push(
                    row![
                        glyph("video-display", fg),
                        column![
                            text(crate::i18n::tr("Depuis un navigateur"))
                                .size(px(22.0))
                                .font(bold)
                                .color(fg),
                            note(
                                crate::i18n::tr(
                                    "Lancez la vidéo en Picture-in-Picture ou en plein écran : \
                                     elle vient se placer ici.",
                                )
                                .to_string(),
                                dim,
                            ),
                        ]
                        .spacing(6.0 * u)
                        .width(Length::Fill),
                    ]
                    .spacing(gap),
                );
        }
        container(col)
            .padding([24.0 * u, 28.0 * u])
            .width(size.width)
            .height(size.height)
            .into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn les_plateformes_remplissent_la_zone() {
        // Sept plateformes et la tuile d'ajout : deux rangées de quatre.
        assert_eq!(tiling(8, 1280.0, 656.0, 12.0), (4, 2));
        assert_eq!(tiling(1, 1280.0, 656.0, 12.0), (1, 1));
        // Portrait : la même zone, 16:9 de la largeur.
        assert_eq!(tiling(8, 720.0, 405.0, 12.0), (4, 2));
        for n in 1..40 {
            let (c, r) = tiling(n, 1280.0, 656.0, 12.0);
            assert!(c * r >= n && c * (r - 1) < n, "{n} : {c}×{r}");
        }
    }

    fn app() -> App {
        let (mut app, _) = App::boot_with(
            std::path::PathBuf::from("/tmp/hyprdesk-panorama-video-tests/config.lua"),
            true,
        );
        let c = std::sync::Arc::make_mut(&mut app.cfg);
        let _ = c.general.panorama.design.set("shortcut_profile", "video");
        app
    }

    #[test]
    fn les_commandes_tiennent_ou_laissent_la_grille() {
        let app = app();
        // Bandeau 2560×720, puis portrait ; trop bas, la grille de touches.
        assert!(
            app.panorama_player_keys(Size::new(627.0, 510.0), 12.0, 67.0)
                .is_some()
        );
        assert!(
            app.panorama_player_keys(Size::new(620.0, 1300.0), 12.0, 67.0)
                .is_some()
        );
        assert!(
            app.panorama_player_keys(Size::new(320.0, 220.0), 12.0, 56.0)
                .is_none()
        );
        // Chaque touche affichée retrouve sa commande.
        let list = app.cfg.general.panorama.design.active_shortcuts();
        for c in [
            "hyprdesk media seek -10",
            "hyprdesk media play-pause",
            "hyprdesk media seek +10",
            "hyprdesk media next",
            "hyprdesk panorama split",
        ] {
            assert!(list.iter().any(|s| s.command == c), "{c}");
        }
    }

    #[test]
    fn regler_le_volume_rend_le_son() {
        let mut app = app();
        app.volume = Some((0.4, true));
        let _ = app.panorama_update(PMsg::Volume(0.5));
        assert_eq!(app.volume.map(|v| v.1), Some(false));
    }

    /// Le code du téléphone ne s'affiche qu'après un appui, et ne reste pas.
    #[test]
    fn le_code_du_telephone_attend_un_appui() {
        let mut app = app();
        assert!(!app.panorama.cast_card);
        let _ = app.panorama_update(PMsg::CastCard(true));
        assert!(app.panorama.cast_card);
        app.panorama_code_expires();
        assert!(app.panorama.cast_card, "il reste le temps de le scanner");
        app.panorama.cast_at = std::time::Instant::now().checked_sub(CODE_SHOWN);
        app.panorama_code_expires();
        assert!(!app.panorama.cast_card);
        for size in [Size::new(560.0, 680.0), Size::new(680.0, 420.0)] {
            let _ = app.panorama_video_column(size, 67.0);
            app.panorama.video = Some(super::super::preview_video("Arte"));
            let _ = app.panorama_video_column(size, 67.0);
            let _ = app.panorama_platforms(size, 67.0, false, Some("raté"));
            app.panorama.video = None;
        }
    }
}
