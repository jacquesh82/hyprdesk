//! Musique : la lecture en cours en grand au milieu du profil Musique, et en
//! ligne sous le sélecteur du profil Raccourcis.

use iced::widget::{Space, button, column, container, image, row, stack, text};
use iced::{Alignment, Border, Element, Length, Size};

use super::{App, Msg, PMsg, entrance, fmt_time, fx, wrap};

/// Nom d'un lecteur : « org.mpris.MediaPlayer2.spotify.instance12 » et ses
/// abrégés → « Spotify ».
fn player_name(id: &str) -> String {
    let short = id
        .trim_start_matches("org.mpris.MediaPlayer2.")
        .split('.')
        .next()
        .unwrap_or(id);
    let mut c = short.chars();
    c.next()
        .map(|f| f.to_uppercase().chain(c).collect())
        .unwrap_or_default()
}

/// Corps du titre : un titre long prend plus de lignes, pas plus de place.
fn title_size(chars: usize) -> f32 {
    match chars {
        0..=24 => 60.0,
        25..=48 => 46.0,
        _ => 36.0,
    }
}

impl App {
    /// Pochette de côté `side` ; un disque en attendant qu'elle arrive.
    fn panorama_cover<'a>(&'a self, side: f32, radius: f32) -> Element<'a, Msg> {
        let (bg, _, accent) = self.panorama_palette();
        match &self.panorama.cover {
            Some((_, h)) => image(h.clone())
                .width(side)
                .height(side)
                .content_fit(iced::ContentFit::Cover)
                .border_radius(radius)
                .into(),
            None => container(fx::album(side, bg, accent))
                .clip(true)
                .style(move |_| container::Style {
                    border: Border::default().rounded(radius),
                    ..Default::default()
                })
                .into(),
        }
    }

    /// Titre et sous-titre (artiste, album) de la lecture en cours.
    fn panorama_media_words(&self) -> (String, String, String) {
        let Some(m) = &self.panorama.media else {
            return (
                crate::i18n::tr("Rien ne joue").to_string(),
                String::new(),
                String::new(),
            );
        };
        let title = if m.title.is_empty() {
            player_name(&m.player)
        } else {
            m.title.clone()
        };
        (title, m.artist.clone(), m.album.clone())
    }

    /// Lecture en cours sur toute la zone du lecteur : la pochette, le titre et
    /// l'avancée, qui se tire au doigt. Les commandes sont dans la colonne des
    /// touches. `across` : la zone prend la largeur de l'écran (portrait).
    pub(super) fn panorama_music_playing<'a>(
        &'a self,
        area: Size,
        target: f32,
        across: bool,
    ) -> Element<'a, Msg> {
        let d = &self.cfg.general.panorama.design;
        let (_, fg, accent) = self.panorama_palette();
        let font = self.panorama_font();
        let strong = iced::Font {
            weight: iced::font::Weight::Semibold,
            ..font
        };
        let dim = fx::alpha(fg, 0.78);
        // Mêmes bords que les plateformes.
        let edge = d.padding + d.gap / 2.0;
        let (side, top, bottom) = if across {
            (edge, edge, edge)
        } else {
            (edge, edge, edge.max(38.0))
        };
        let (w, h) = (
            (area.width - 2.0 * side).max(1.0),
            (area.height - top - bottom).max(1.0),
        );
        let u = (h / 650.0).min(w / 1220.0).clamp(0.45, 1.4);
        let px = move |v: f32| (v * u * d.text_scale).max(12.0);
        let cover = h.min(w * 0.44);
        let (title, artist, album) = self.panorama_media_words();
        let media = self.panorama.media.as_ref();
        let playing = media.is_some_and(|m| m.playing);
        let state = row![
            container(Space::new())
                .width(14.0 * u)
                .height(14.0 * u)
                .style(move |_| container::Style {
                    background: Some(if playing { accent } else { dim }.into()),
                    border: Border::default().rounded(7.0 * u),
                    ..Default::default()
                }),
            text(format!(
                "{} · {}",
                crate::i18n::tr(if playing { "En lecture" } else { "En pause" }),
                media.map(|m| player_name(&m.player)).unwrap_or_default()
            ))
            .size(px(22.0))
            .font(font)
            .color(dim)
            .wrapping(text::Wrapping::None),
        ]
        .spacing(12.0 * u)
        .align_y(Alignment::Center);
        let mut words = column![
            state,
            Space::new().height(18.0 * u),
            entrance::title(
                text(title.clone())
                    .size(px(title_size(title.chars().count())))
                    .line_height(1.15)
                    .font(strong)
                    .color(fg),
                title,
            ),
        ];
        for (line, size, ink) in [(artist, 32.0, fg), (album, 24.0, dim)] {
            if !line.is_empty() {
                words = words.push(Space::new().height(12.0 * u)).push(
                    container(entrance::title(
                        text(line.clone())
                            .size(px(size))
                            .font(font)
                            .color(ink)
                            .wrapping(text::Wrapping::None),
                        line,
                    ))
                    .clip(true),
                );
            }
        }
        let mut col = column![
            container(words)
                .width(Length::Fill)
                .height(Length::Fill)
                .center_y(Length::Fill)
                .clip(true)
        ];
        if let Some((bar, at, length)) = self.panorama_progress(target) {
            col = col.push(bar).push(
                row![
                    wonderful_iced::number(at as f64, fmt_time(at))
                        .size(px(24.0))
                        .color(fg),
                    Space::new().width(Length::Fill),
                    text(fmt_time(length)).size(px(24.0)).font(font).color(dim),
                ]
                .align_y(Alignment::Center),
            );
        }
        let front = container(
            row![
                self.panorama_cover(cover, d.radius),
                col.width(Length::Fill).height(Length::Fill),
            ]
            .spacing(44.0 * u)
            .align_y(Alignment::Center),
        )
        .padding(iced::Padding {
            top,
            left: side,
            right: side + 12.0 * u,
            bottom,
        })
        .width(area.width)
        .height(area.height);
        // La pochette, très atténuée, donne sa couleur au fond.
        match &self.panorama.cover {
            Some((_, h)) => stack![
                image(h.clone())
                    .width(area.width)
                    .height(area.height)
                    .content_fit(iced::ContentFit::Cover)
                    .opacity(0.14_f32),
                front
            ]
            .into(),
            None => front.into(),
        }
    }

    /// Lecture en cours en une ligne, au-dessus des touches du profil
    /// Raccourcis : pochette, titre, les trois commandes.
    pub(super) fn panorama_media_strip<'a>(&'a self, size: Size, target: f32) -> Element<'a, Msg> {
        let d = &self.cfg.general.panorama.design;
        let (bg, fg, _) = self.panorama_palette();
        let font = self.panorama_font();
        let pad = 12.0;
        let side = (size.height - 2.0 * pad).max(24.0);
        // Titre et touches d'abord : la pochette s'efface d'une ligne étroite.
        let key = target.min(side).min(size.width * 0.16);
        let keys_w = 3.0 * key + 16.0;
        let art = size.width - keys_w - side - 4.0 * pad >= 140.0;
        let (title, artist, _) = self.panorama_media_words();
        let playing = self.panorama.media.as_ref().is_some_and(|m| m.playing);
        let line = |s: String, px: f32, ink| {
            entrance::title(
                text(s.clone())
                    .size((px * d.text_scale).clamp(12.0, 26.0))
                    .font(font)
                    .color(ink)
                    .wrapping(text::Wrapping::None),
                s,
            )
        };
        let mut words = column![line(title, side * 0.2, fg)].spacing(4);
        if !artist.is_empty() {
            words = words.push(line(artist, side * 0.16, fx::alpha(fg, 0.78)));
        }
        let control = |icon: &'static str, command: &'static str, main: bool| {
            self.panorama_wide_key(
                move |ink| {
                    crate::ui::icons::glyph(icon, key * 0.46, ink)
                        .unwrap_or_else(|| Space::new().into())
                },
                (key.into(), key.into()),
                main,
                wrap(PMsg::Control(command)),
            )
        };
        let mut strip = row![].spacing(pad).align_y(Alignment::Center);
        if art {
            strip = strip.push(self.panorama_cover(side, d.radius.min(14.0)));
        }
        strip = strip
            .push(container(words).width(Length::Fill).clip(true))
            .push(
                row![
                    control("media-skip-backward", "Previous", false),
                    control(
                        if playing {
                            "media-playback-pause"
                        } else {
                            "media-playback-start"
                        },
                        "PlayPause",
                        true
                    ),
                    control("media-skip-forward", "Next", false),
                ]
                .spacing(8),
            );
        // Un appui à côté des commandes ne traverse pas la ligne.
        let radius = d.radius;
        button(strip.height(Length::Fill))
            .width(size.width)
            .height(size.height)
            .padding(pad)
            .clip(true)
            .style(move |_, _| button::Style {
                background: Some(fx::alpha(bg, 0.6).into()),
                border: Border {
                    radius: radius.into(),
                    width: 1.0,
                    color: fx::alpha(fg, 0.2),
                },
                text_color: fg,
                ..Default::default()
            })
            .into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noms_des_lecteurs() {
        for (id, name) in [
            ("spotify", "Spotify"),
            ("Spotify", "Spotify"),
            ("org.mpris.MediaPlayer2.vlc", "Vlc"),
            ("chromium.instance1234", "Chromium"),
            ("", ""),
        ] {
            assert_eq!(player_name(id), name);
        }
    }

    #[test]
    fn titre_long_plus_petit() {
        assert!(title_size(10) > title_size(40));
        assert!(title_size(40) > title_size(90));
    }
}
