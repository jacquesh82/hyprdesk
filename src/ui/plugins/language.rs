//! Paquet intégré « Langue et région » (MLG-469) : le réglage de Général des
//! Réglages Système de macOS. La langue de hyprdesk, la langue des
//! applications (`LANG`), la région des formats (dates, nombres, monnaie,
//! papier, mesures), le premier jour de la semaine et l'heure sur 24 ou 12
//! heures, avec un aperçu des formats. Une langue absente du système se
//! génère au moment où on la choisit (pkexec). Domaine : `crate::region`.
//!
//! Contrat d'un paquet de réglages : voir `docs/PLUGINS.md`.

use std::collections::BTreeSet;

use crate::i18n::text;
use iced::widget::{column, pick_list, radio, row};
use iced::{Alignment, Element, Length, Task};

use super::super::panel::PanelMsg;
use super::super::{App, Msg as UiMsg};
use super::{PluginInfo, PluginMsg};
use crate::region::{self, Entry};

pub const INFO: PluginInfo = PluginInfo {
    id: "language",
    label: "Langue et région",
    icon: "preferences-desktop-locale",
    summary: "Langue de hyprdesk et des applications, formats régionaux, premier jour de la semaine, 24 heures.",
    builtin: true,
};

pub fn wrap(m: Msg) -> UiMsg {
    UiMsg::Panel(PanelMsg::Plugin(PluginMsg::Language(m)))
}

/// Une option des listes : la valeur du réglage (vide : celle par défaut)
/// et ce que la liste en affiche.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Choice {
    pub value: String,
    pub label: String,
}

impl std::fmt::Display for Choice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.label)
    }
}

/// Réglage que vise une langue choisie.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    Apps,
    Formats,
}

#[derive(Debug, Clone, Default)]
pub struct State {
    pub loaded: bool,
    /// Locales que la glibc sait générer, triées par nom affiché.
    pub entries: Vec<(Entry, String)>,
    pub generated: BTreeSet<String>,
    pub can_generate: bool,
    /// `LANG` du système (`/etc/locale.conf`).
    pub system: String,
    pub apps_choices: Vec<Choice>,
    pub formats_choices: Vec<Choice>,
    /// Locale en cours de génération.
    pub generating: Option<String>,
    pub error: Option<String>,
}

#[derive(Debug, Clone)]
pub enum Msg {
    Loaded(Box<State>),
    /// Langue de l'interface : `auto`, `fr`, `en`.
    Interface(&'static str),
    Apps(Choice),
    Formats(Choice),
    FirstWeekday(Choice),
    Hours(&'static str),
    Generated(Target, String, Result<(), String>),
}

/// `LANG=` de `/etc/locale.conf`, sinon celui de l'environnement.
fn system_lang() -> String {
    std::fs::read_to_string("/etc/locale.conf")
        .ok()
        .and_then(|t| {
            t.lines().find_map(|l| {
                l.trim()
                    .strip_prefix("LANG=")
                    .map(|v| v.trim().trim_matches('"').to_string())
            })
        })
        .filter(|v| !v.is_empty())
        .or_else(|| std::env::var("LANG").ok())
        .unwrap_or_default()
}

fn read() -> State {
    build(
        region::supported(),
        region::generated(),
        system_lang(),
        region::can_generate(),
    )
}

/// État de l'écran pour ces locales possibles, générées et du système.
fn build(
    supported: Vec<Entry>,
    generated: BTreeSet<String>,
    system: String,
    can_generate: bool,
) -> State {
    let mut entries: Vec<(Entry, String)> = supported
        .into_iter()
        .map(|e| {
            let l = region::label(&e.name);
            (e, l)
        })
        .collect();
    entries.sort_by_key(|e| e.1.to_lowercase());
    let named = |name: &str| {
        if name.is_empty() {
            "C".to_string()
        } else {
            region::label(name)
        }
    };
    let list = |first: Choice| {
        std::iter::once(first)
            .chain(entries.iter().map(|(e, l)| Choice {
                value: e.name.clone(),
                label: if region::is_generated(&generated, &e.name) {
                    l.clone()
                } else {
                    crate::tr!("{l} — à installer", l = l)
                },
            }))
            .collect::<Vec<_>>()
    };
    let apps_choices = list(Choice {
        value: String::new(),
        label: crate::tr!("Celle du système : {l}", l = named(&system)),
    });
    let formats_choices = list(Choice {
        value: String::new(),
        label: crate::i18n::tr("Celle de la langue des applications").to_string(),
    });
    State {
        loaded: true,
        can_generate,
        entries,
        generated,
        system,
        apps_choices,
        formats_choices,
        generating: None,
        error: None,
    }
}

/// Données de l'aperçu (`hyprdesk preview`, scène `langue-region`) : quelques
/// locales, dont deux installées.
pub fn demo(s: &mut State) {
    let supported = [
        "de_DE", "en_GB", "en_US", "es_ES", "fr_FR", "it_IT", "ja_JP",
    ]
    .iter()
    .map(|b| Entry {
        name: format!("{b}.UTF-8"),
        line: format!("{b}.UTF-8 UTF-8"),
    })
    .collect();
    let generated = region::parse_generated("C.utf8\nen_US.utf8\nfr_FR.utf8\n");
    *s = build(supported, generated, "en_US.UTF-8".into(), true);
}

pub fn load() -> Task<UiMsg> {
    Task::perform(
        async { tokio::task::spawn_blocking(read).await.unwrap_or_default() },
        |s| wrap(Msg::Loaded(Box::new(s))),
    )
}

fn weekday_name(d: chrono::Weekday, locale: chrono::Locale) -> String {
    // Un lundi connu, décalé jusqu'au jour voulu.
    let monday = chrono::NaiveDate::from_ymd_opt(2026, 11, 30).unwrap_or_default();
    let day = monday + chrono::Duration::days(d.num_days_from_monday() as i64);
    let s = day.format_localized("%A", locale).to_string();
    let mut c = s.chars();
    c.next()
        .map(|f| f.to_uppercase().chain(c).collect())
        .unwrap_or_default()
}

impl App {
    fn language_note(&self, s: String, color: iced::Color) -> Element<'_, UiMsg> {
        text(s)
            .font(self.font)
            .size(crate::ui::tokens::ts(12.0))
            .color(color)
            .width(Length::Fill)
            .into()
    }

    pub(in crate::ui) fn language_page(&self) -> Element<'_, UiMsg> {
        let dim = self.ink().dim;
        let fg = self.ink().fg;
        let g = &self.cfg.general;
        let Some(s) = self
            .panel
            .as_ref()
            .map(|p| &p.language)
            .filter(|s| s.loaded)
        else {
            return text("Lecture…")
                .font(self.font)
                .size(crate::ui::tokens::ts(13.0))
                .color(dim)
                .into();
        };
        let lang: &'static str = match g.language.as_str() {
            "fr" => "fr",
            "en" => "en",
            _ => "auto",
        };
        let selected = |list: &[Choice], v: &str| list.iter().find(|c| c.value == v).cloned();
        let mut col = column![
            self.section("Langue de hyprdesk"),
            self.field(
                "Langue de l'interface",
                "language",
                row![
                    self.focusable(
                        radio(
                            crate::i18n::tr("Celle du système"),
                            "auto",
                            Some(lang),
                            |v| wrap(Msg::Interface(v))
                        )
                        .font(self.font)
                    ),
                    self.focusable(
                        radio("Français", "fr", Some(lang), |v| wrap(Msg::Interface(v)))
                            .font(self.font)
                    ),
                    self.focusable(
                        radio("English", "en", Some(lang), |v| wrap(Msg::Interface(v)))
                            .font(self.font)
                    ),
                ]
                .spacing(16),
            ),
            self.section("Langue des applications"),
            self.field(
                "Langue",
                "locale_apps",
                self.choosable(
                    pick_list(
                        &s.apps_choices[..],
                        selected(&s.apps_choices, &g.locale_apps),
                        |c| wrap(Msg::Apps(c))
                    )
                    .font(self.font)
                    .width(Length::Fixed(360.0))
                ),
            ),
            self.language_note(
                crate::i18n::tr(
                    "Menus et messages des applications (LANG). Valent pour les applications lancées ensuite, et pour toute la session à la prochaine connexion."
                )
                .to_string(),
                dim
            ),
            self.section("Région"),
            self.field(
                "Formats",
                "locale_formats",
                self.choosable(
                    pick_list(
                        &s.formats_choices[..],
                        selected(&s.formats_choices, &g.locale_formats),
                        |c| wrap(Msg::Formats(c))
                    )
                    .font(self.font)
                    .width(Length::Fixed(360.0))
                ),
            ),
            self.language_note(
                crate::i18n::tr(
                    "Dates, nombres, monnaie, format de papier et unités de mesure des applications (LC_TIME, LC_NUMERIC, LC_MONETARY, LC_PAPER, LC_MEASUREMENT)."
                )
                .to_string(),
                dim
            ),
        ]
        .spacing(10);

        // Aperçu des formats de la région en vigueur.
        let region_name =
            region::effective(&g.locale_formats, &g.locale_apps, |k| std::env::var(k).ok());
        let (_, twelve) = region::resolve(
            &g.locale_apps,
            &g.locale_formats,
            &g.locale_first_weekday,
            &g.locale_hours,
            |k| std::env::var(k).ok(),
        );
        if let Some(locale) = region::chrono_of(&region_name) {
            let f = region::formats(locale);
            let now = chrono::Local::now();
            let hour = chrono::Timelike::hour(&now);
            let time_fmt = region::clock_format_with("%H:%M", twelve, hour, locale);
            let lines: [(&str, String); 5] = [
                ("Date", now.format_localized(f.date, locale).to_string()),
                (
                    "Date longue",
                    now.format_localized("%A %-d %B %Y", locale).to_string(),
                ),
                ("Heure", now.format_localized(&time_fmt, locale).to_string()),
                ("Nombre", f.number(1_234_567.89, 2)),
                ("Monnaie", f.money(1_234.56)),
            ];
            let mut preview = column![
                text(crate::tr!("Aperçu : {r}", r = region::label(&region_name)))
                    .font(self.font)
                    .size(crate::ui::tokens::ts(12.0))
                    .color(dim)
            ]
            .spacing(4);
            for (k, v) in lines {
                preview = preview.push(
                    row![
                        text(k)
                            .font(self.font)
                            .size(crate::ui::tokens::ts(12.0))
                            .color(dim)
                            .width(Length::Fixed(120.0)),
                        iced::widget::text(v)
                            .font(self.font)
                            .size(crate::ui::tokens::ts(13.0))
                            .color(fg),
                    ]
                    .align_y(Alignment::Center),
                );
            }
            col = col.push(preview);
        }

        // Calendrier et heure de hyprdesk.
        let region_f = region::chrono_of(&region_name).map(region::formats);
        let name_of = |d| weekday_name(d, crate::i18n::chrono_locale());
        let default_week = region_f.map_or(chrono::Weekday::Mon, |f| f.first_weekday);
        let week_choices: Vec<Choice> = std::iter::once(Choice {
            value: String::new(),
            label: crate::tr!("Celui de la région : {d}", d = name_of(default_week)),
        })
        .chain(
            [
                ("monday", chrono::Weekday::Mon),
                ("sunday", chrono::Weekday::Sun),
                ("saturday", chrono::Weekday::Sat),
            ]
            .into_iter()
            .map(|(v, d)| Choice {
                value: v.to_string(),
                label: name_of(d),
            }),
        )
        .collect();
        let week_selected = selected(&week_choices, &g.locale_first_weekday);
        let hours: &'static str = match g.locale_hours.as_str() {
            "24" => "24",
            "12" => "12",
            _ => "",
        };
        let region_hours = if region_f.is_some_and(|f| f.twelve_hours) {
            crate::i18n::tr("Celle de la région : 12 heures")
        } else {
            crate::i18n::tr("Celle de la région : 24 heures")
        };
        col = col.push(self.section("Calendrier et horloge"));
        col = col.push(
            self.field(
                "Premier jour de la semaine",
                "locale_first_weekday",
                self.choosable(
                    pick_list(week_choices, week_selected, |c| wrap(Msg::FirstWeekday(c)))
                        .font(self.font)
                        .width(Length::Fixed(260.0)),
                ),
            ),
        );
        col = col.push(
            self.field(
                "Heure",
                "locale_hours",
                row![
                    self.focusable(
                        radio(region_hours, "", Some(hours), |v| wrap(Msg::Hours(v)))
                            .font(self.font)
                    ),
                    self.focusable(
                        radio(crate::i18n::tr("24 heures"), "24", Some(hours), |v| wrap(
                            Msg::Hours(v)
                        ))
                        .font(self.font)
                    ),
                    self.focusable(
                        radio(crate::i18n::tr("12 heures"), "12", Some(hours), |v| wrap(
                            Msg::Hours(v)
                        ))
                        .font(self.font)
                    ),
                ]
                .spacing(16),
            ),
        );
        col = col.push(self.language_note(
            crate::i18n::tr(
                "Calendriers et horloges de hyprdesk : barre, widgets, Panorama. Les applications suivent la région."
            )
            .to_string(),
            dim,
        ));

        // Langues installées et génération.
        col = col.push(self.section("Langues installées"));
        if let Some(n) = &s.generating {
            col = col.push(self.language_note(
                crate::tr!(
                    "Installation de {l}… (mot de passe administrateur demandé)",
                    l = region::label(n)
                ),
                fg,
            ));
        }
        if let Some(e) = &s.error {
            col = col.push(self.language_note(e.clone(), crate::ui::tone::warning()));
        }
        if !s.can_generate {
            col = col.push(self.language_note(
                crate::i18n::tr(
                    "Ce système ne génère pas les langues par locale-gen : installez celles qu'il vous faut avec le gestionnaire de paquets de la distribution."
                )
                .to_string(),
                dim,
            ));
        }
        let installed: Vec<&str> = s
            .entries
            .iter()
            .filter(|(e, _)| region::is_generated(&s.generated, &e.name))
            .map(|(_, l)| l.as_str())
            .collect();
        col = col.push(self.language_note(
            if installed.is_empty() {
                crate::i18n::tr("Aucune langue installée en dehors de C.").to_string()
            } else {
                installed.join(" · ")
            },
            fg,
        ));
        col = col.push(self.language_note(
            crate::i18n::tr(
                "Une langue « à installer » s'installe quand on la choisit (/etc/locale.gen, puis locale-gen)."
            )
            .to_string(),
            dim,
        ));
        col.into()
    }

    /// Choix d'une langue : posée tout de suite si elle est installée,
    /// sinon installée d'abord, puis posée.
    fn language_pick(&mut self, target: Target, value: String) -> Task<UiMsg> {
        let Some(s) = self.panel.as_mut().map(|p| &mut p.language) else {
            return Task::none();
        };
        if value.is_empty() || region::is_generated(&s.generated, &value) {
            s.error = None;
            match target {
                Target::Apps => self.settings.locale_apps = Some(value),
                Target::Formats => self.settings.locale_formats = Some(value),
            }
            return self.commit();
        }
        if s.generating.is_some() {
            return Task::none();
        }
        if !s.can_generate {
            s.error = Some(crate::tr!(
                "{l} n'est pas installée, et ce système ne la génère pas par locale-gen.",
                l = region::label(&value)
            ));
            return Task::none();
        }
        let Some(entry) = s
            .entries
            .iter()
            .find(|(e, _)| e.name == value)
            .map(|(e, _)| e.clone())
        else {
            return Task::none();
        };
        s.error = None;
        s.generating = Some(value.clone());
        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || region::generate(&entry))
                    .await
                    .unwrap_or_else(|e| Err(e.to_string()))
            },
            move |r| wrap(Msg::Generated(target, value.clone(), r)),
        )
    }

    pub(in crate::ui) fn language_update(&mut self, m: Msg) -> Task<UiMsg> {
        match m {
            Msg::Loaded(st) => {
                if let Some(p) = self.panel.as_mut() {
                    // Une génération en cours ou une erreur restent affichées.
                    let (generating, error) =
                        (p.language.generating.take(), p.language.error.take());
                    p.language = *st;
                    p.language.generating = generating;
                    p.language.error = error;
                }
                Task::none()
            }
            Msg::Interface(l) => {
                self.settings.language = Some(l.to_string());
                self.commit()
            }
            Msg::Apps(c) => self.language_pick(Target::Apps, c.value),
            Msg::Formats(c) => self.language_pick(Target::Formats, c.value),
            Msg::FirstWeekday(c) => {
                self.settings.locale_first_weekday = Some(c.value);
                self.commit()
            }
            Msg::Hours(h) => {
                self.settings.locale_hours = Some(h.to_string());
                self.commit()
            }
            Msg::Generated(target, value, r) => {
                if let Some(p) = self.panel.as_mut() {
                    p.language.generating = None;
                }
                match r {
                    Ok(()) => {
                        tracing::info!("{}", crate::tr!("langue installée : {l}", l = value));
                        match target {
                            Target::Apps => self.settings.locale_apps = Some(value),
                            Target::Formats => self.settings.locale_formats = Some(value),
                        }
                        Task::batch([self.commit(), load()])
                    }
                    Err(e) => {
                        if let Some(p) = self.panel.as_mut() {
                            p.language.error = Some(e);
                        }
                        load()
                    }
                }
            }
        }
    }
}
