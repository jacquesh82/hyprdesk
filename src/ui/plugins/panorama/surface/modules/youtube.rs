//! Tuile YouTube (MLG-619) : le suivi d'une chaîne
//! (`crate::panorama::modules::youtube`). En haut les chiffres et leurs
//! gains, puis les dernières vidéos comparées à leur médiane, puis la liste,
//! triable. Un appui sur une vidéo l'ouvre dans le navigateur ; sur
//! l'en-tête, relit la chaîne ; « Studio » ouvre ses statistiques privées.

use std::time::{Duration, Instant};

use chrono::{DateTime, Utc};
use iced::widget::{Space, button, column, container, row, scrollable, text};
use iced::{Alignment, Border, Color, Element, Length, Size, Task};

use super::super::{App, Msg, PMsg, fx, wrap};
use crate::i18n::tr;
use crate::panorama::modules::{news, youtube};

/// Relevé de la chaîne tant que la tuile est à l'écran.
const SHOWN: Duration = Duration::from_secs(15 * 60);
/// Tuile hors de l'écran : l'historique continue, d'heure en heure.
const HIDDEN: Duration = Duration::from_secs(60 * 60);
/// Lecture échouée : nouvel essai plus tôt.
const RETRY: Duration = Duration::from_secs(2 * 60);
/// Deux relectures demandées : au moins si loin l'une de l'autre.
const MIN: Duration = Duration::from_secs(20);
/// Barres du graphique des dernières vidéos, au plus.
const BARS: usize = 15;

/// Mesures de dessin de la tuile.
#[derive(Clone, Copy)]
struct Ink {
    fg: Color,
    dim: Color,
    accent: Color,
    font: iced::Font,
    bold: iced::Font,
    scale: f32,
}

impl Ink {
    fn text<'a>(&self, s: impl Into<String>, size: f32, c: Color) -> iced::widget::Text<'a> {
        text(s.into())
            .size(crate::ui::tokens::ts(size) * self.scale)
            .font(self.font)
            .color(c)
    }
}

/// Une barre d'un graphique : valeur, mise en avant, adresse ouverte.
struct Bar {
    value: u64,
    strong: bool,
    link: String,
}

/// Un chiffre de la chaîne : libellé, valeur, (précision, sens du gain).
type Figure = (&'static str, String, Option<(String, i64)>);

fn studio(id: &str) -> String {
    format!("https://studio.youtube.com/channel/{id}/analytics")
}

impl App {
    /// La tuile est-elle à l'écran (composition, bande, zone d'accueil) ?
    fn panorama_youtube_shown(&self) -> bool {
        let d = &self.cfg.general.panorama.design;
        self.panorama_surfs().iter().any(|s| {
            self.panorama_geo(s).panes.iter().any(|p| {
                p.widget == youtube::ID
                    || (p.widget == "modules"
                        && d.shortcut_profile == "system"
                        && d.modules().iter().any(|m| m == youtube::ID))
            })
        }) || self.panorama.split.as_ref().is_some_and(|sp| {
            sp.guest.is_none() && !sp.picking && sp.modules.iter().any(|m| m == youtube::ID)
        })
    }

    /// Relit la chaîne réglée (aucune : rien).
    pub(in crate::ui) fn panorama_youtube_refresh(&mut self) -> Task<Msg> {
        let channel = youtube::channel(&self.cfg);
        let p = &mut self.panorama;
        if p.youtube_channel != channel {
            p.youtube = None;
            p.youtube_error = None;
            p.youtube_channel = channel.clone();
        }
        p.youtube_at = Some(Instant::now());
        p.youtube_busy = !channel.is_empty();
        if channel.is_empty() {
            return Task::none();
        }
        Task::perform(
            async move {
                let read = channel.clone();
                let r = tokio::task::spawn_blocking(move || youtube::fetch(&read))
                    .await
                    .unwrap_or_else(|e| Err(e.to_string()));
                (channel, r)
            },
            |(channel, r)| wrap(PMsg::YoutubeRead(channel, r)),
        )
    }

    /// À chaque battement : relevé quand il est temps, ou aussitôt si la
    /// chaîne réglée a changé.
    pub(in crate::ui::plugins::panorama::surface) fn panorama_youtube_tick(&mut self) -> Task<Msg> {
        let p = &self.panorama;
        if p.youtube_channel != youtube::channel(&self.cfg) {
            return self.panorama_youtube_refresh();
        }
        if p.youtube_channel.is_empty() || p.youtube_busy {
            return Task::none();
        }
        let every = if p.youtube_error.is_some() {
            RETRY
        } else if self.panorama_youtube_shown() {
            SHOWN
        } else {
            HIDDEN
        };
        if p.youtube_at.is_some_and(|t| t.elapsed() < every) {
            return Task::none();
        }
        self.panorama_youtube_refresh()
    }

    pub(in crate::ui::plugins::panorama::surface) fn panorama_youtube_update(
        &mut self,
        m: PMsg,
    ) -> Task<Msg> {
        match m {
            PMsg::YoutubeRead(channel, r) => {
                // Relevé d'une ancienne chaîne (réglage changé depuis) : écarté.
                if channel != youtube::channel(&self.cfg) {
                    return Task::none();
                }
                let p = &mut self.panorama;
                p.youtube_channel = channel;
                p.youtube_at = Some(Instant::now());
                p.youtube_busy = false;
                match r {
                    Ok(r) => {
                        p.youtube = Some(r);
                        p.youtube_error = None;
                    }
                    // Les chiffres précédents restent, avec la raison.
                    Err(e) => p.youtube_error = Some(e),
                }
                Task::none()
            }
            PMsg::YoutubeRefresh => {
                let p = &mut self.panorama;
                p.last_press = Some(Instant::now());
                if p.youtube_busy || p.youtube_at.is_some_and(|t| t.elapsed() < MIN) {
                    return Task::none();
                }
                self.panorama_youtube_refresh()
            }
            PMsg::YoutubeSort(s) => {
                self.panorama.last_press = Some(Instant::now());
                self.panorama.youtube_sort = s;
                Task::none()
            }
            PMsg::YoutubeOpen(link) => self.panorama_news_update(PMsg::NewsOpen(link)),
            _ => Task::none(),
        }
    }

    pub(in crate::ui::plugins::panorama::surface) fn panorama_youtube<'a>(
        &'a self,
        size: Size,
    ) -> Element<'a, Msg> {
        let (_, fg, accent) = self.panorama_palette();
        let font = self.panorama_font();
        let ink = Ink {
            fg,
            dim: Color { a: 0.62, ..fg },
            accent,
            font,
            bold: iced::Font {
                weight: iced::font::Weight::Semibold,
                ..font
            },
            scale: self.cfg.general.panorama.design.text_scale,
        };
        let p = &self.panorama;
        let compact = size.height < 300.0 || size.width < 340.0;
        let pad = if compact { 10.0 } else { 18.0 };
        let gap = if compact { 6.0 } else { 12.0 };
        let inner = (size.width - 2.0 * pad).max(80.0);

        let state = if p.youtube_busy {
            tr("Lecture…").to_string()
        } else {
            match p.youtube_at.map(|t| t.elapsed().as_secs() / 60) {
                Some(0) => tr("à l'instant").to_string(),
                Some(m) => crate::tr!("il y a {n} min", n = m),
                None => String::new(),
            }
        };
        let title = p.youtube.as_ref().map_or("YouTube", |r| &r.channel.title);
        let mut head = row![
            button(
                row![
                    container(
                        ink.text(title, if compact { 15.0 } else { 22.0 }, fg)
                            .font(ink.bold)
                            .wrapping(text::Wrapping::None)
                    )
                    .width(Length::Fill)
                    .clip(true),
                    ink.text(state, 12.0, ink.dim)
                        .wrapping(text::Wrapping::None),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
            )
            .padding(0)
            .width(Length::Fill)
            .on_press(wrap(PMsg::YoutubeRefresh))
            .style(|_, _| button::Style::default()),
        ]
        .spacing(10)
        .align_y(Alignment::Center);
        if let Some(r) = p.youtube.as_ref().filter(|_| inner >= 260.0) {
            head = head.push(self.youtube_chip(
                ink,
                "Studio".into(),
                false,
                PMsg::YoutubeOpen(studio(&r.channel.id)),
            ));
        }
        let mut body = column![head].spacing(gap);
        if let Some(e) = p
            .youtube_error
            .as_ref()
            .or_else(|| p.youtube.as_ref().and_then(|r| r.warning.as_ref()))
        {
            body = body.push(ink.text(e.clone(), 11.0, crate::ui::tone::warning()));
        }
        if youtube::channel(&self.cfg).is_empty() {
            body = body.push(ink.text(
                tr(
                    "Aucune chaîne suivie : appui long ici, ou Réglages → Plugins → Modules → YouTube.",
                ),
                13.0,
                ink.dim,
            ));
        } else if let Some(r) = &p.youtube {
            let now = Utc::now();
            body = body.push(self.youtube_figures(ink, r, now, inner, compact));
            // Lecture sans clé : ce que la clé ajouterait, et où la saisir.
            if !compact && r.warning.is_none() && r.channel.count.is_none() {
                body = body.push(ink.text(
                    tr(
                        "Abonnés, vues de la chaîne et commentaires : ajoutez une clé API dans Réglages → Plugins → Modules → YouTube.",
                    ),
                    11.0,
                    ink.dim,
                ));
            }
            if size.height >= 460.0 {
                body = body.push(self.youtube_charts(ink, r, now, inner));
            }
            if !compact {
                let mut tabs = row![].spacing(6);
                for (s, label) in youtube::Sort::ALL {
                    tabs = tabs.push(self.youtube_chip(
                        ink,
                        tr(label).to_string(),
                        p.youtube_sort == s,
                        PMsg::YoutubeSort(s),
                    ));
                }
                body = body.push(tabs.wrap());
            }
            let list = column(
                youtube::sorted(r, p.youtube_sort, now)
                    .into_iter()
                    .map(|v| self.youtube_video(ink, r, v, now, inner, compact)),
            )
            .spacing(2)
            // La barre de défilement ne couvre pas les comparaisons.
            .padding(iced::Padding::ZERO.right(14));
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
        }
        container(body)
            .padding(pad)
            .width(Length::Fill)
            .height(Length::Fill)
            .into()
    }

    fn youtube_chip<'a>(&self, ink: Ink, label: String, on: bool, m: PMsg) -> Element<'a, Msg> {
        self.panorama_feedback(
            button(ink.text(label, 12.0, ink.fg).wrapping(text::Wrapping::None))
                .padding([6, 12])
                .on_press(wrap(m))
                .style(move |_, st| button::Style {
                    background: Some(
                        fx::alpha(
                            if on { ink.accent } else { ink.fg },
                            match (on, st) {
                                (_, button::Status::Pressed) => 0.45,
                                (true, _) => 0.35,
                                (false, button::Status::Hovered) => 0.14,
                                (false, _) => 0.08,
                            },
                        )
                        .into(),
                    ),
                    border: Border::default().rounded(14),
                    ..Default::default()
                }),
        )
    }

    /// Les chiffres de la chaîne, du plus au moins important ; ceux qui ne
    /// tiennent pas (tuile compacte : une seule ligne) ne sont pas montrés.
    fn youtube_figures<'a>(
        &self,
        ink: Ink,
        r: &youtube::Report,
        now: DateTime<Utc>,
        width: f32,
        compact: bool,
    ) -> Element<'a, Msg> {
        let c = &r.channel;
        let gained = |g: Option<youtube::Gain>| {
            g.map(|g| {
                (
                    crate::tr!(
                        "{n} en {d}",
                        n = youtube::signed(g.delta),
                        d = youtube::span_label(g.span)
                    ),
                    g.delta,
                )
            })
        };
        let mut l: Vec<Figure> = Vec::new();
        if let Some(s) = c.subs {
            l.push(("Abonnés", youtube::short(s), gained(r.subs_gain(28))));
        }
        if let Some(g) = r.day_views() {
            l.push((
                "Vues gagnées",
                youtube::signed(g.delta),
                Some((
                    crate::tr!(
                        "en {d}, {n} vidéos",
                        d = youtube::span_label(g.span),
                        n = c.videos.len()
                    ),
                    0,
                )),
            ));
        }
        if let Some(v) = c.views {
            l.push((
                "Vues de la chaîne",
                youtube::short(v),
                gained(r.total_gain(28)),
            ));
        }
        if let Some((next, days)) = r.milestone() {
            l.push((
                "Prochain palier",
                youtube::short(next),
                days.map(|d| (crate::tr!("dans {n} j à ce rythme", n = d), 0)),
            ));
        }
        if let Some(e) = r.engagement() {
            l.push((
                "Engagement",
                youtube::percent(e),
                Some((tr("réactions par vue").to_string(), 0)),
            ));
        }
        if let Some(d) = r.cadence() {
            let last = c.videos.first().map(|v| news::age(v.when, now));
            l.push((
                "Une vidéo tous les",
                youtube::days_label(d),
                last.map(|a| (crate::tr!("dernière : {age}", age = a), 0)),
            ));
        }
        for (label, short) in [("Médiane des vidéos", false), ("Médiane des Shorts", true)] {
            if let Some(m) = r.median(short, now) {
                l.push((
                    label,
                    youtube::short(m),
                    Some((tr("vues, après une semaine").to_string(), 0)),
                ));
            }
        }
        let gap = 8.0;
        let min = if compact { 104.0 } else { 150.0 };
        let cols =
            (((width + gap) / (min * ink.scale + gap)).floor() as usize).clamp(1, l.len().max(1));
        if compact {
            l.truncate(cols);
        }
        let mut lines = column![].spacing(gap);
        let mut cards = l.into_iter().peekable();
        while cards.peek().is_some() {
            let mut line = row![].spacing(gap);
            for _ in 0..cols {
                let Some((label, value, note)) = cards.next() else {
                    // Rangée incomplète : mêmes largeurs que les autres.
                    line = line.push(Space::new().width(Length::FillPortion(1)));
                    continue;
                };
                let mut card = column![
                    ink.text(tr(label), 11.0, ink.dim)
                        .wrapping(text::Wrapping::None),
                    ink.text(value, if compact { 17.0 } else { 24.0 }, ink.fg)
                        .font(ink.bold)
                        .wrapping(text::Wrapping::None),
                ]
                .spacing(2);
                let (note, way) = note.unwrap_or_default();
                card = card.push(
                    ink.text(
                        note,
                        11.0,
                        match way {
                            1.. => crate::ui::tone::success(),
                            0 => ink.dim,
                            _ => crate::ui::tone::warning(),
                        },
                    )
                    .wrapping(text::Wrapping::None),
                );
                line = line.push(
                    container(card)
                        .width(Length::FillPortion(1))
                        .padding(if compact { [6, 8] } else { [10, 12] })
                        .clip(true)
                        .style(move |_| container::Style {
                            background: Some(fx::alpha(ink.fg, 0.06).into()),
                            border: Border::default().rounded(12),
                            ..Default::default()
                        }),
                );
            }
            lines = lines.push(line);
        }
        lines.into()
    }

    /// Les dernières vidéos (au-dessus de leur médiane : en couleur), et les
    /// vues par jour dès trois jours d'historique.
    fn youtube_charts<'a>(
        &self,
        ink: Ink,
        r: &youtube::Report,
        now: DateTime<Utc>,
        width: f32,
    ) -> Element<'a, Msg> {
        // De la plus ancienne à la plus récente, comme un calendrier.
        let videos: Vec<Bar> = r
            .channel
            .videos
            .iter()
            .take(BARS)
            .rev()
            .map(|v| Bar {
                value: v.views,
                strong: r.ratio(v, now).is_some_and(|x| x >= 1.0),
                link: v.link.clone(),
            })
            .collect();
        let daily = r.daily();
        let days: Vec<Bar> = daily
            .iter()
            .skip(daily.len().saturating_sub(28))
            .map(|(_, n)| Bar {
                value: *n,
                strong: true,
                link: String::new(),
            })
            .collect();
        let first = self.youtube_bars(
            ink,
            tr("Vues des dernières vidéos (en couleur : au-dessus de la médiane)"),
            videos,
        );
        if days.len() < 3 || width < 560.0 {
            return first;
        }
        row![first, self.youtube_bars(ink, tr("Vues par jour"), days)]
            .spacing(18)
            .into()
    }

    fn youtube_bars<'a>(&self, ink: Ink, title: &str, bars: Vec<Bar>) -> Element<'a, Msg> {
        const H: f32 = 84.0;
        let max = bars.iter().map(|b| b.value).max().unwrap_or(0).max(1);
        let mut line = row![].spacing(4).align_y(Alignment::End);
        for b in bars {
            let h = (H * b.value as f32 / max as f32).max(2.0);
            let fill = if b.strong {
                fx::alpha(ink.accent, 0.9)
            } else {
                fx::alpha(ink.fg, 0.28)
            };
            let bar = container(Space::new())
                .width(Length::Fill)
                .height(h)
                .style(move |_| container::Style {
                    background: Some(fill.into()),
                    border: Border::default().rounded(3),
                    ..Default::default()
                });
            // Toute la hauteur se touche, pas la barre seule.
            let cell = container(bar)
                .width(Length::Fill)
                .height(H)
                .align_y(iced::alignment::Vertical::Bottom);
            line = line.push(if b.link.is_empty() {
                Element::from(cell)
            } else {
                button(cell)
                    .padding(0)
                    .width(Length::Fill)
                    .on_press(wrap(PMsg::YoutubeOpen(b.link)))
                    .style(|_, _| button::Style::default())
                    .into()
            });
        }
        column![
            row![
                container(
                    ink.text(title, 11.0, ink.dim)
                        .wrapping(text::Wrapping::None)
                )
                .width(Length::Fill)
                .clip(true),
                ink.text(
                    crate::tr!("max. {n}", n = youtube::short(max)),
                    11.0,
                    ink.dim
                )
                .wrapping(text::Wrapping::None),
            ]
            .spacing(8),
            line
        ]
        .spacing(6)
        .width(Length::Fill)
        .into()
    }

    /// Une vidéo : titre, puis ses chiffres ; à droite, sa comparaison.
    fn youtube_video<'a>(
        &self,
        ink: Ink,
        r: &youtube::Report,
        v: &youtube::Video,
        now: DateTime<Utc>,
        width: f32,
        compact: bool,
    ) -> Element<'a, Msg> {
        let mut meta = vec![
            news::age(v.when, now),
            crate::tr!("{n} vues", n = youtube::short(v.views)),
        ];
        if v.short {
            meta.insert(0, "Short".into());
        }
        if let Some(p) = r.pace(v, now) {
            meta.push(youtube::pace_label(p));
        }
        if !compact && width >= 420.0 {
            if let Some(n) = v.likes {
                meta.push(crate::tr!("{n} J'aime", n = youtube::short(n)));
            }
            if let Some(n) = v.comments {
                meta.push(crate::tr!("{n} commentaires", n = youtube::short(n)));
            }
            if let Some(e) = youtube::engagement(v) {
                meta.push(crate::tr!("{p} d'engagement", p = youtube::percent(e)));
            }
        }
        meta.retain(|m| !m.is_empty());
        let mut line = row![
            column![
                ink.text(v.title.clone(), if compact { 13.0 } else { 15.0 }, ink.fg),
                ink.text(meta.join(" · "), if compact { 10.0 } else { 12.0 }, ink.dim),
            ]
            .spacing(3)
            .width(Length::Fill)
        ]
        .spacing(10)
        .align_y(Alignment::Center);
        if let Some(x) = r.ratio(v, now) {
            let c = if x >= 1.0 {
                crate::ui::tone::success()
            } else {
                ink.dim
            };
            line = line.push(
                ink.text(youtube::times(x), if compact { 13.0 } else { 16.0 }, c)
                    .font(ink.bold)
                    .wrapping(text::Wrapping::None),
            );
        }
        let fg = ink.fg;
        self.panorama_feedback(
            button(line)
                .width(Length::Fill)
                .padding([if compact { 6 } else { 10 }, 10])
                .on_press(wrap(PMsg::YoutubeOpen(v.link.clone())))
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
    }
}
