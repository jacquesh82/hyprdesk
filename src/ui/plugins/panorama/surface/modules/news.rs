//! Tuile Actualités (MLG-558) : les derniers titres des flux réglés
//! (`crate::panorama::modules::news`), du plus récent au plus ancien. Un
//! appui sur un titre ouvre l'article dans le navigateur ; un appui sur
//! l'en-tête relit les flux. Seconde page de la zone centrale (le lecteur
//! vidéo), module de la bande et de la zone d'accueil, widget des
//! compositions.

use std::time::{Duration, Instant};

use iced::widget::{Space, button, column, container, row, scrollable, text};
use iced::{Alignment, Border, Color, Element, Length, Size, Task};

use super::super::{App, Msg, PMsg, fx, wrap};
use crate::panorama::modules::news;

/// Relevé des flux tant que la tuile est à l'écran.
const NEWS_EVERY: Duration = Duration::from_secs(10 * 60);
/// Aucun titre et des flux en erreur (réseau absent…) : nouvel essai plus tôt.
const NEWS_RETRY: Duration = Duration::from_secs(60);
/// Deux relectures demandées : au moins si loin l'une de l'autre.
const NEWS_MIN: Duration = Duration::from_secs(20);
/// Largeur d'une colonne de titres : au-delà, une colonne de plus.
const COLUMN: f32 = 440.0;

impl App {
    /// Des Actualités sont-elles à l'écran ? Page de la zone centrale,
    /// zone d'une composition, module de la bande du profil Raccourcis ou de
    /// la zone d'accueil du côte à côte.
    pub(in crate::ui::plugins::panorama::surface) fn panorama_news_shown(&self) -> bool {
        let d = &self.cfg.general.panorama.design;
        self.panorama_surfs().iter().any(|s| {
            self.panorama_geo(s).panes.iter().any(|p| {
                p.widget == news::ID
                    || (p.widget == "video" && self.panorama_player_news())
                    || (p.widget == "modules"
                        && d.shortcut_profile == "system"
                        && d.modules().iter().any(|m| m == news::ID))
            })
        }) || self.panorama.split.as_ref().is_some_and(|sp| {
            sp.guest.is_none() && !sp.picking && sp.modules.iter().any(|m| m == news::ID)
        })
    }

    /// La zone centrale montre-t-elle sa page Actualités ? Seulement sans
    /// vidéo : une vidéo ouverte ou accueillie reprend toute la zone.
    pub(in crate::ui::plugins::panorama::surface) fn panorama_player_news(&self) -> bool {
        self.panorama.player_page == 1
            && self.panorama.video.is_none()
            && self.panorama.radio.is_none()
    }

    /// Relit les flux réglés.
    fn panorama_news_refresh(&mut self) -> Task<Msg> {
        self.panorama.news_at = Some(Instant::now());
        let urls = news::feeds(&self.cfg);
        self.panorama.news_feeds = urls.clone();
        let wanted: Vec<String> = urls.iter().filter_map(|u| news::normalize(u)).collect();
        Task::perform(
            async move {
                let read = wanted.clone();
                let (items, errors) = tokio::task::spawn_blocking(move || news::fetch_all(&read))
                    .await
                    .unwrap_or_default();
                (urls, items, errors)
            },
            |(urls, items, errors)| wrap(PMsg::NewsRead(urls, items, errors)),
        )
    }

    /// À chaque battement (et quand la tuile paraît) : relevé quand elle est
    /// là et qu'il est temps, ou aussitôt si les flux réglés ont changé.
    pub(in crate::ui::plugins::panorama::surface) fn panorama_news_tick(&mut self) -> Task<Msg> {
        if !self.panorama_news_shown() {
            return Task::none();
        }
        let changed = self.panorama.news_feeds != news::feeds(&self.cfg);
        let every = if self.panorama.news.is_empty() && !self.panorama.news_errors.is_empty() {
            NEWS_RETRY
        } else {
            NEWS_EVERY
        };
        if !changed && self.panorama.news_at.is_some_and(|t| t.elapsed() < every) {
            return Task::none();
        }
        self.panorama_news_refresh()
    }

    pub(in crate::ui::plugins::panorama::surface) fn panorama_news_update(
        &mut self,
        m: PMsg,
    ) -> Task<Msg> {
        match m {
            PMsg::NewsRead(urls, items, errors) => {
                // Relevé d'anciens flux (réglage changé depuis) : écarté.
                if urls != news::feeds(&self.cfg) {
                    return Task::none();
                }
                self.panorama.news_read = true;
                // Rien de lu : les titres précédents restent, avec la raison.
                if !items.is_empty() || errors.is_empty() {
                    self.panorama.news = items;
                }
                self.panorama.news_errors = errors;
                Task::none()
            }
            PMsg::NewsRefresh => {
                self.panorama.last_press = Some(Instant::now());
                if self
                    .panorama
                    .news_at
                    .is_some_and(|t| t.elapsed() < NEWS_MIN)
                {
                    return Task::none();
                }
                self.panorama_news_refresh()
            }
            PMsg::NewsOpen(link) => {
                self.panorama.last_press = Some(Instant::now());
                if link.is_empty() {
                    return Task::none();
                }
                Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || {
                            crate::launch::open_path_checked(std::path::Path::new(&link))
                        })
                        .await
                        .unwrap_or_else(|e| Err(e.to_string()))
                    },
                    |r| {
                        if let Err(e) = r {
                            tracing::warn!("Panorama : Actualités : {e}");
                        }
                        Msg::Noop
                    },
                )
            }
            _ => Task::none(),
        }
    }

    /// La tuile : en-tête (relire), puis les titres, en colonnes si la
    /// place le permet ; un titre touché ouvre son article.
    pub(in crate::ui::plugins::panorama::surface) fn panorama_news<'a>(
        &'a self,
        size: Size,
    ) -> Element<'a, Msg> {
        let (_, fg, accent) = self.panorama_palette();
        let dim = Color { a: 0.62, ..fg };
        let scale = self.cfg.general.panorama.design.text_scale;
        let font = self.panorama_font();
        let semibold = iced::Font {
            weight: iced::font::Weight::Semibold,
            ..font
        };
        let compact = size.height < 220.0 || size.width < 260.0;
        let pad = if compact { 10.0 } else { 18.0 };
        let p = &self.panorama;

        // En-tête : titre et état ; un appui relit les flux.
        let state = if !p.news_read && p.news.is_empty() {
            crate::i18n::tr("Lecture…").to_string()
        } else if let Some(at) = p.news_at {
            let m = at.elapsed().as_secs() / 60;
            if m < 1 {
                crate::i18n::tr("à l'instant").to_string()
            } else {
                crate::tr!("il y a {n} min", n = m)
            }
        } else {
            String::new()
        };
        let head = button(
            row![
                text(crate::i18n::tr("Actualités"))
                    .size(crate::ui::tokens::ts(if compact { 15.0 } else { 22.0 }) * scale)
                    .font(semibold)
                    .color(fg),
                Space::new().width(Length::Fill),
                text(state)
                    .size(crate::ui::tokens::ts(12.0) * scale)
                    .font(font)
                    .color(dim),
            ]
            .align_y(Alignment::Center),
        )
        .padding(0)
        .width(Length::Fill)
        .on_press(wrap(PMsg::NewsRefresh))
        .style(|_, _| button::Style::default());

        let feeds = news::feeds(&self.cfg);
        let mut body = column![head].spacing(if compact { 6.0 } else { 12.0 });
        if feeds.is_empty() {
            body = body.push(
                text(crate::i18n::tr(
                    "Aucun flux réglé : ajoutez-en dans Réglages → Plugins → Modules → Actualités.",
                ))
                .size(crate::ui::tokens::ts(13.0) * scale)
                .font(font)
                .color(dim),
            );
        }
        if !p.news_errors.is_empty() && (p.news.is_empty() || !compact) {
            body = body.push(
                text(p.news_errors.join(" ; "))
                    .size(crate::ui::tokens::ts(11.0) * scale)
                    .font(font)
                    .color(crate::ui::tone::warning()),
            );
        }

        let now = chrono::Utc::now();
        let title_size = crate::ui::tokens::ts(if compact { 13.0 } else { 17.0 }) * scale;
        let meta_size = crate::ui::tokens::ts(if compact { 10.0 } else { 12.0 }) * scale;
        let item = |it: &'a news::Item| -> Element<'a, Msg> {
            let age = news::age(it.when, now);
            let meta = if age.is_empty() {
                it.source.clone()
            } else {
                format!("{} · {age}", it.source)
            };
            self.panorama_feedback(
                button(
                    column![
                        text(meta)
                            .size(meta_size)
                            .font(font)
                            .color(Color { a: 0.85, ..accent })
                            .wrapping(text::Wrapping::None),
                        text(it.title.clone()).size(title_size).font(font).color(fg),
                    ]
                    .spacing(3)
                    .width(Length::Fill),
                )
                .width(Length::Fill)
                .padding([if compact { 6.0 } else { 10.0 }, 10.0])
                .on_press(wrap(PMsg::NewsOpen(it.link.clone())))
                .style(move |_, st| button::Style {
                    background: Some(
                        fx::alpha(
                            fg,
                            match st {
                                button::Status::Pressed => 0.16,
                                button::Status::Hovered => 0.09,
                                _ => 0.0,
                            },
                        )
                        .into(),
                    ),
                    border: Border::default().rounded(10),
                    ..Default::default()
                }),
            )
        };
        let cols = ((size.width - 2.0 * pad) / COLUMN).floor().clamp(1.0, 3.0) as usize;
        let shown = &p.news;
        // Premier relevé : la place des titres, colonne par colonne.
        if !p.news_read && shown.is_empty() && !feeds.is_empty() {
            let high = meta_size + title_size * 2.0 + 14.0;
            body = body.push(
                row((0..cols).map(|_| {
                    column((0..4).map(|_| {
                        wonderful_iced::skeleton(Length::Fill, high)
                            .radius(10.0)
                            .color(fg)
                            .into()
                    }))
                    .spacing(8)
                    .width(Length::Fill)
                    .into()
                }))
                .spacing(pad),
            );
        }
        let list: Element<'a, Msg> = if cols == 1 {
            column(shown.iter().map(item)).spacing(2).into()
        } else {
            // Colonnes remplies l'une après l'autre : la plus récente en haut
            // à gauche, la lecture descend puis passe à droite.
            let per = shown.len().div_ceil(cols).max(1);
            row(shown.chunks(per).map(|c| {
                column(c.iter().map(item))
                    .spacing(2)
                    .width(Length::Fill)
                    .into()
            }))
            .spacing(pad)
            .into()
        };
        body = body.push(
            scrollable(list)
                .width(Length::Fill)
                .height(Length::Fill)
                .style(move |t, st| {
                    let mut s = scrollable::default(t, st);
                    s.vertical_rail.scroller.background = fx::alpha(fg, 0.25).into();
                    s.vertical_rail.background = None;
                    s
                }),
        );
        container(body)
            .padding(pad)
            .width(Length::Fill)
            .height(Length::Fill)
            .into()
    }
}
