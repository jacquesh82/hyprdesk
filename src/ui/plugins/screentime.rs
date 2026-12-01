//! Paquet intégré « Temps d'écran » (MLG-482) : le volet des Réglages
//! Système de macOS. Le temps passé aujourd'hui, heure par heure et
//! application par application, la semaine, des rappels de pause et une
//! limite du jour.
//!
//! Le relevé est celui du démon (`crate::screentime::Tracker`, tenu par
//! `App::screentime`) : la page lit le jour en cours en direct, et les jours
//! d'avant sur le disque. Ce qui est aligné sur freedesktop (identité des
//! applications, inactivité, enregistrement, rappels) est dit dans
//! `crate::screentime`.
//!
//! Contrat d'un paquet de réglages : voir `docs/PLUGINS.md`.

use std::collections::HashMap;

use chrono::{Datelike, NaiveDate, Timelike};
use iced::widget::{Space, button, column, container, pick_list, row, text};
use iced::{Alignment, Element, Length, Task};

use super::super::panel::PanelMsg;
use super::super::{App, Msg as UiMsg};
use super::{PluginInfo, PluginMsg};
use crate::screentime::{Prefs, duration};

pub const INFO: PluginInfo = PluginInfo {
    id: "screentime",
    label: "Temps d'écran",
    icon: "hyprdesk-screen-time",
    summary: "Temps passé par application, rappels de pause et limite du jour.",
    builtin: true,
};

pub fn wrap(m: Msg) -> UiMsg {
    UiMsg::Panel(PanelMsg::Plugin(PluginMsg::ScreenTime(m)))
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct State {
    pub loaded: bool,
    /// Les 6 jours d'avant (du plus ancien à hier), lus sur le disque.
    pub past: Vec<(NaiveDate, u64)>,
    /// Nom et icône de chaque application (classe de fenêtre).
    pub names: HashMap<String, (String, Option<String>)>,
    /// `remember-app-usage` illisible (gsettings absent).
    pub no_gsettings: bool,
    /// « Effacer » armé.
    pub confirm_clear: bool,
}

#[derive(Debug, Clone)]
pub enum Msg {
    Loaded(Box<State>),
    Record(bool),
    Pause(Minutes),
    Limit(Minutes),
    ClearAsk,
    Clear,
    ClearCancel,
    Cleared(NaiveDate),
}

/// Une durée en minutes (0 : coupé) et son libellé.
#[derive(Debug, Clone, PartialEq)]
pub struct Minutes(pub u32, pub String);

impl std::fmt::Display for Minutes {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.1)
    }
}

fn choices(values: &[u32], off: &str, current: u32) -> (Vec<Minutes>, Option<Minutes>) {
    let mut v = values.to_vec();
    if !v.contains(&current) {
        v.push(current);
        v.sort_unstable();
    }
    let list: Vec<Minutes> = v
        .into_iter()
        .map(|m| {
            let label = if m == 0 {
                crate::i18n::tr(off).to_string()
            } else {
                duration(u64::from(m) * 60)
            };
            Minutes(m, label)
        })
        .collect();
    let cur = list.iter().find(|m| m.0 == current).cloned();
    (list, cur)
}

/// Le nom et l'icône d'une classe de fenêtre : l'entrée de bureau du même
/// identifiant ou dont `StartupWMClass` correspond (spec Desktop Entry),
/// sinon la classe.
pub fn app_name(class: &str, apps: &[crate::launch::AppInfo]) -> (String, Option<String>) {
    if class.is_empty() {
        return (
            crate::i18n::tr("Bureau").to_string(),
            Some("user-desktop".into()),
        );
    }
    let lc = class.to_lowercase();
    let found = apps.iter().find(|a| {
        a.id.to_lowercase() == lc
            || a.wm_class
                .as_deref()
                .is_some_and(|w| w.eq_ignore_ascii_case(class))
    });
    match found {
        Some(a) if !a.name.trim().is_empty() => (a.name.clone(), a.icon.clone()),
        _ => (
            class.to_string(),
            crate::launch::icon_name_for_class(class, apps),
        ),
    }
}

/// De quoi remplir la page, lu hors du fil de l'interface.
pub fn load_for(app: &App) -> Task<UiMsg> {
    let classes: Vec<String> = app
        .screentime
        .day
        .by_app()
        .into_iter()
        .map(|(c, _)| c)
        .collect();
    let apps = app.apps.clone();
    Task::perform(
        async move {
            tokio::task::spawn_blocking(move || {
                let today = chrono::Local::now().date_naive();
                let mut past = crate::screentime::week(today);
                past.pop();
                let names = classes
                    .iter()
                    .map(|c| (c.clone(), app_name(c, &apps)))
                    .collect();
                State {
                    loaded: true,
                    past,
                    names,
                    no_gsettings: crate::gsettings::get_bool(
                        crate::screentime::PRIVACY,
                        crate::screentime::RECORD_KEY,
                    )
                    .is_none(),
                    confirm_clear: false,
                }
            })
            .await
            .unwrap_or_default()
        },
        |s| wrap(Msg::Loaded(Box::new(s))),
    )
}

/// Les barres d'un graphique : hauteurs (px) proportionnelles au maximum.
pub fn bar_heights(values: &[u64], max_px: f32) -> Vec<f32> {
    let max = values.iter().copied().max().unwrap_or(0);
    values
        .iter()
        .map(|v| {
            if max == 0 || *v == 0 {
                0.0
            } else {
                (*v as f32 / max as f32 * max_px).max(2.0)
            }
        })
        .collect()
}

const DAY_SHORT: [&str; 7] = ["lun.", "mar.", "mer.", "jeu.", "ven.", "sam.", "dim."];

impl App {
    /// Relevé régulier du temps d'écran (toutes les 30 s) : comptes, rappels,
    /// enregistrement ; le premier lit les réglages et le jour en cours, et
    /// chaque heure le ménage passe (corbeille, jours de plus de 30 jours).
    pub(in crate::ui) fn screentime_tick(&mut self) -> Task<UiMsg> {
        if self.preview {
            return Task::none();
        }
        let local = chrono::Local::now().naive_local();
        let today = local.date();
        let mut tasks: Vec<Task<UiMsg>> = Vec::new();
        let hour = local.hour();
        if self.chores_at != Some((today, hour)) {
            let first = self.chores_at.is_none();
            self.chores_at = Some((today, hour));
            tasks.push(Task::perform(
                async move {
                    tokio::task::spawn_blocking(move || {
                        let purged = crate::privacy::housekeeping();
                        if purged > 0 {
                            tracing::info!("corbeille : {purged} élément(s) ancien(s) supprimé(s)");
                        }
                        crate::screentime::purge(today);
                        first.then(|| {
                            (
                                Prefs::load(),
                                crate::screentime::recording(),
                                today,
                                crate::screentime::load_day(today),
                            )
                        })
                    })
                    .await
                    .ok()
                    .flatten()
                },
                |r| match r {
                    Some((p, rec, d, day)) => UiMsg::ScreenTimeInit(p, rec, d, day),
                    None => UiMsg::Noop,
                },
            ));
        }
        let alerts = self
            .screentime
            .tick(std::time::Instant::now(), local, crate::lock::running());
        for a in alerts {
            tasks.push(Task::perform(crate::screentime::notify(a), |_| UiMsg::Noop));
        }
        let dirty = self.screentime.take_dirty();
        if !dirty.is_empty() {
            tasks.push(Task::perform(
                async move {
                    let _ = tokio::task::spawn_blocking(move || {
                        for (d, day) in dirty {
                            if let Err(e) = crate::screentime::save_day(d, &day) {
                                tracing::warn!("temps d'écran : {e}");
                            }
                        }
                    })
                    .await;
                },
                |_| UiMsg::Noop,
            ));
        }
        Task::batch(tasks)
    }

    pub(in crate::ui) fn screentime_page(&self) -> Element<'_, UiMsg> {
        let ink = self.ink();
        let Some(s) = self
            .panel
            .as_ref()
            .map(|p| &p.screentime)
            .filter(|s| s.loaded)
        else {
            return crate::i18n::text("Lecture…")
                .font(self.font)
                .size(crate::ui::tokens::ts(13.0))
                .color(ink.dim)
                .into();
        };
        let small = |t: String| {
            text(t)
                .font(self.font)
                .size(crate::ui::tokens::ts(12.0))
                .color(ink.dim)
                .width(Length::Fill)
        };
        let tr = |t: &str| crate::i18n::tr(t).to_string();
        let accent = ink.accent;
        let bar = move |h: f32, w: Length| -> Element<'_, UiMsg> {
            container(Space::new().width(Length::Fill).height(h))
                .width(w)
                .style(move |_: &iced::Theme| container::Style {
                    background: Some(accent.into()),
                    border: iced::Border {
                        radius: 3.0.into(),
                        ..iced::Border::default()
                    },
                    ..container::Style::default()
                })
                .into()
        };
        let t = &self.screentime;
        let mut col = column![small(tr(
            "Le temps passé devant l'écran, application par application. Il s'arrête quand la session est inactive depuis une minute (une vidéo qui joue compte) ou verrouillée. Tout reste sur cette machine."
        ))]
        .spacing(10);

        if s.no_gsettings {
            col = col.push(small(tr(
                "gsettings est absent : l'enregistrement ne peut pas être coupé d'ici.",
            )));
        } else {
            col = col.push(self.field(
                "Enregistrer le temps passé dans les applications",
                "",
                self.focusable(self.toggle(t.recording).on_toggle(|v| wrap(Msg::Record(v)))),
            ));
        }
        if !t.recording {
            col = col.push(small(tr(
                "Coupé (org.gnome.desktop.privacy remember-app-usage) : rien n'est retenu, les rappels de pause restent.",
            )));
        }

        // Aujourd'hui.
        col = col.push(self.section("Aujourd'hui"));
        let total = t.day.total();
        col = col.push(
            text(duration(total))
                .font(self.title_font())
                .size(crate::ui::tokens::ts(26.0))
                .color(ink.fg),
        );
        let hours = t.day.by_hour();
        let heights = bar_heights(&hours, 64.0);
        let mut chart = row![]
            .spacing(2)
            .align_y(Alignment::End)
            .height(Length::Fixed(66.0));
        for h in heights {
            chart = chart.push(
                container(bar(h, Length::Fill))
                    .height(Length::Fixed(66.0))
                    .align_y(Alignment::End)
                    .width(Length::FillPortion(1)),
            );
        }
        col = col.push(chart);
        let mut scale = row![].width(Length::Fill);
        for (i, label) in ["0 h", "6 h", "12 h", "18 h"].iter().enumerate() {
            scale = scale.push(
                text(*label)
                    .font(self.font)
                    .size(crate::ui::tokens::ts(11.0))
                    .color(ink.dim)
                    .width(Length::FillPortion(6)),
            );
            let _ = i;
        }
        col = col.push(scale);

        let apps = t.day.by_app();
        if apps.is_empty() {
            col = col.push(small(tr("Rien encore aujourd'hui.")));
        }
        let top = apps.first().map(|a| a.1).unwrap_or(0).max(1);
        let shown = 8usize;
        for (class, secs) in apps.iter().take(shown) {
            let (name, icon) = s
                .names
                .get(class)
                .cloned()
                .unwrap_or_else(|| app_name(class, &[]));
            let icon_el: Element<'_, UiMsg> = icon
                .as_deref()
                .and_then(|i| self.icon_named(i, 20.0, ink.dim))
                .unwrap_or_else(|| Space::new().width(20).height(20).into());
            let ratio = (*secs as f32 / top as f32).clamp(0.02, 1.0);
            col = col.push(
                row![
                    icon_el,
                    column![
                        row![
                            text(name)
                                .font(self.font)
                                .size(crate::ui::tokens::ts(13.0))
                                .color(ink.fg)
                                .width(Length::Fill),
                            text(duration(*secs))
                                .font(self.font)
                                .size(crate::ui::tokens::ts(12.0))
                                .color(ink.dim),
                        ]
                        .spacing(8),
                        row![
                            bar(5.0, Length::FillPortion((ratio * 1000.0) as u16)),
                            Space::new().width(Length::FillPortion(
                                ((1.0 - ratio) * 1000.0).max(1.0) as u16
                            )),
                        ],
                    ]
                    .spacing(4)
                    .width(Length::Fill),
                ]
                .spacing(10)
                .align_y(Alignment::Center),
            );
        }
        if apps.len() > shown {
            let rest: u64 = apps.iter().skip(shown).map(|a| a.1).sum();
            col = col.push(small(crate::tr!(
                "Autres applications : {d}",
                d = duration(rest)
            )));
        }

        // La semaine : les jours d'avant, puis aujourd'hui en direct.
        col = col.push(self.section("Cette semaine"));
        let today = t.date.unwrap_or_else(|| chrono::Local::now().date_naive());
        let mut week: Vec<(NaiveDate, u64)> = s.past.clone();
        week.push((today, total));
        let values: Vec<u64> = week.iter().map(|d| d.1).collect();
        let heights = bar_heights(&values, 64.0);
        let mut days = row![].spacing(8).width(Length::Fill);
        for ((d, secs), h) in week.iter().zip(heights) {
            let label = DAY_SHORT[d.weekday().num_days_from_monday() as usize];
            days = days.push(
                column![
                    container(bar(h, Length::Fill))
                        .height(Length::Fixed(66.0))
                        .align_y(Alignment::End),
                    text(crate::i18n::tr(label))
                        .font(self.font)
                        .size(crate::ui::tokens::ts(11.0))
                        .color(if *d == today { ink.fg } else { ink.dim }),
                    text(if *secs == 0 {
                        "—".to_string()
                    } else {
                        duration(*secs)
                    })
                    .font(self.font)
                    .size(crate::ui::tokens::ts(10.0))
                    .color(ink.dim),
                ]
                .spacing(3)
                .align_x(Alignment::Center)
                .width(Length::FillPortion(1)),
            );
        }
        col = col.push(days);
        let counted: Vec<u64> = values.iter().copied().filter(|v| *v > 0).collect();
        if !counted.is_empty() {
            let avg = counted.iter().sum::<u64>() / counted.len() as u64;
            col = col.push(small(crate::tr!(
                "Moyenne : {d} par jour d'utilisation.",
                d = duration(avg)
            )));
        }

        // Rappels.
        col = col.push(self.section("Rappels"));
        let (list, cur) = choices(&[0, 20, 30, 45, 60, 90], "Jamais", t.prefs.pause);
        col = col.push(
            self.field(
                "Rappel de pause",
                "",
                self.choosable(
                    pick_list(list, cur, |m| wrap(Msg::Pause(m)))
                        .font(self.font)
                        .width(Length::Fixed(200.0)),
                ),
            ),
        );
        col = col.push(small(tr(
            "Une notification après ce temps d'activité sans pause ; cinq minutes d'absence comptent comme une pause.",
        )));
        let (list, cur) = choices(
            &[0, 60, 120, 180, 240, 300, 360, 480],
            "Aucune",
            t.prefs.limit,
        );
        col = col.push(
            self.field(
                "Limite du jour",
                "",
                self.choosable(
                    pick_list(list, cur, |m| wrap(Msg::Limit(m)))
                        .font(self.font)
                        .width(Length::Fixed(200.0)),
                ),
            ),
        );
        col = col.push(small(tr(
            "Une notification, une fois par jour, quand le temps d'écran l'atteint. Rien n'est bloqué.",
        )));

        // Historique.
        col = col.push(self.section("Historique"));
        col = col.push(small(tr(
            "Gardé 30 jours sur cette machine, dans ~/.local/state/hyprdesk/temps-ecran.",
        )));
        let mut clear = row![].spacing(10);
        if s.confirm_clear {
            clear = clear
                .push(
                    self.focusable(
                        button(
                            crate::i18n::text("Effacer vraiment")
                                .font(self.font)
                                .size(crate::ui::tokens::ts(12.0)),
                        )
                        .padding([4, 10])
                        .style(button::danger)
                        .on_press(wrap(Msg::Clear)),
                    ),
                )
                .push(
                    self.focusable(
                        button(
                            crate::i18n::text("Annuler")
                                .font(self.font)
                                .size(crate::ui::tokens::ts(12.0)),
                        )
                        .padding([4, 10])
                        .style(button::secondary)
                        .on_press(wrap(Msg::ClearCancel)),
                    ),
                );
        } else {
            clear = clear.push(
                self.focusable(
                    button(
                        crate::i18n::text("Effacer l'historique")
                            .font(self.font)
                            .size(crate::ui::tokens::ts(12.0)),
                    )
                    .padding([4, 10])
                    .style(button::secondary)
                    .on_press(wrap(Msg::ClearAsk)),
                ),
            );
        }
        col = col.push(clear);
        col.into()
    }

    pub(in crate::ui) fn screentime_update(&mut self, m: Msg) -> Task<UiMsg> {
        match m {
            Msg::Loaded(s) => {
                let icons: Vec<Task<UiMsg>> = s
                    .names
                    .values()
                    .filter_map(|(_, i)| i.as_deref())
                    .map(|i| self.want_icon(i))
                    .collect();
                if let Some(p) = self.panel.as_mut() {
                    p.screentime = *s;
                }
                Task::batch(icons)
            }
            Msg::Record(v) => {
                self.screentime.recording = v;
                Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || {
                            crate::gsettings::set(
                                crate::screentime::PRIVACY,
                                crate::screentime::RECORD_KEY,
                                &v.to_string(),
                            )
                        })
                        .await
                        .unwrap_or_else(|e| Err(e.to_string()))
                    },
                    |r| {
                        if let Err(e) = r {
                            tracing::warn!("temps d'écran : {e}");
                        }
                        UiMsg::Noop
                    },
                )
            }
            Msg::Pause(m) => {
                self.screentime.prefs.pause = m.0;
                save_prefs(self.screentime.prefs)
            }
            Msg::Limit(m) => {
                self.screentime.prefs.limit = m.0;
                save_prefs(self.screentime.prefs)
            }
            Msg::ClearAsk | Msg::ClearCancel => {
                if let Some(p) = self.panel.as_mut() {
                    p.screentime.confirm_clear = matches!(m, Msg::ClearAsk);
                }
                Task::none()
            }
            Msg::Clear => {
                if let Some(p) = self.panel.as_mut() {
                    p.screentime.confirm_clear = false;
                }
                let today = chrono::Local::now().date_naive();
                Task::perform(
                    async move {
                        let _ = tokio::task::spawn_blocking(crate::screentime::clear).await;
                        today
                    },
                    |d| wrap(Msg::Cleared(d)),
                )
            }
            Msg::Cleared(d) => {
                self.screentime.resume(d, crate::screentime::Day::default());
                load_for(self)
            }
        }
    }
}

/// Enregistre les rappels hors du fil de l'interface.
fn save_prefs(p: Prefs) -> Task<UiMsg> {
    Task::perform(
        async move {
            let _ = tokio::task::spawn_blocking(move || {
                if let Err(e) = p.save() {
                    tracing::warn!("temps d'écran : {e}");
                }
            })
            .await;
        },
        |_| UiMsg::Noop,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn barres() {
        assert_eq!(bar_heights(&[0, 0], 60.0), [0.0, 0.0]);
        let h = bar_heights(&[30, 60, 1], 60.0);
        assert_eq!(h[1], 60.0);
        assert_eq!(h[0], 30.0);
        assert_eq!(h[2], 2.0, "une barre non nulle se voit");
    }

    #[test]
    fn choix_des_rappels() {
        let (l, c) = choices(&[0, 30, 60], "Jamais", 45);
        assert_eq!(l.iter().map(|m| m.0).collect::<Vec<_>>(), [0, 30, 45, 60]);
        assert_eq!(c.unwrap().0, 45);
        assert_eq!(l[2].1, "45 min");
    }

    #[test]
    fn nom_des_applications() {
        let apps = vec![crate::launch::AppInfo {
            id: "org.mozilla.firefox".into(),
            name: "Firefox".into(),
            icon: Some("firefox".into()),
            wm_class: None,
            ..Default::default()
        }];
        assert_eq!(app_name("org.mozilla.firefox", &apps).0, "Firefox");
        assert_eq!(app_name("", &apps).0, "Bureau");
        assert_eq!(app_name("inconnue", &apps).0, "inconnue");
    }
}
