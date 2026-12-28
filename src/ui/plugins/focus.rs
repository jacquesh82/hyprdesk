//! Paquet intégré « Concentration » (MLG-479) : le volet des Réglages
//! Système de macOS. Le « Ne pas déranger » du centre de notifications et
//! des modes nommés (Travail, Nuit, ceux qu'on ajoute) : chacun laisse passer
//! les notifications de ses applications autorisées et peut s'allumer à
//! heures fixes ; par-dessus, le passage des alertes critiques, application
//! par application (HIG PAT-05).
//!
//! Les modes sont gardés par `focus::Modes` ; l'allumage passe par la
//! commande `notifications focus …`, celle de la barre et de la ligne de
//! commande.
//!
//! Contrat d'un paquet de réglages : voir `docs/PLUGINS.md`.

use crate::focus::{DAY_SHORT, DND, Mode, Modes};
use crate::i18n::text;
use crate::notifications::{Authorizations, Passage};
use iced::widget::{Space, button, column, container, pick_list, row, text_input};
use iced::{Alignment, Element, Length, Task};

use super::super::panel::PanelMsg;
use super::super::toasts::{self, card_app, passage_key};
use super::super::{App, Msg as UiMsg};
use super::{PluginInfo, PluginMsg};

pub const INFO: PluginInfo = PluginInfo {
    id: "focus",
    label: "Concentration",
    icon: "weather-clear-night",
    summary: "Ne pas déranger et modes Concentration : applications autorisées, heures fixes.",
    builtin: true,
};

pub fn wrap(m: Msg) -> UiMsg {
    UiMsg::Panel(PanelMsg::Plugin(PluginMsg::Focus(m)))
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct State {
    pub modes: Modes,
    /// Applications connues (clés de `toasts::passage_key`) : celles des
    /// notifications, puis celles qu'un mode autorise déjà.
    pub apps: Vec<String>,
    /// Passage des alertes critiques (HIG PAT-05).
    pub passage: Passage,
    /// Applications installées (entrées de bureau XDG), par nom : de quoi en
    /// autoriser une qui n'a encore rien envoyé.
    pub installed: Vec<Installed>,
    pub loaded: bool,
    /// Le mode dont les réglages sont ouverts.
    pub editing: Option<String>,
    /// « Supprimer ce mode » armé : le clic suivant supprime.
    pub confirm_delete: bool,
}

/// Une application installée : identifiant d'entrée de bureau (la clé de
/// ses notifications quand elle les signe de l'indice `desktop-entry`), nom
/// et icône de l'entrée.
#[derive(Debug, Clone, PartialEq)]
pub struct Installed {
    pub id: String,
    pub name: String,
    pub icon: Option<String>,
}

impl std::fmt::Display for Installed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.name)
    }
}

#[derive(Debug, Clone)]
pub enum Msg {
    Loaded(State),
    /// Autoriser dans le mode ouvert une application installée, choisie au
    /// menu.
    AddApp(Installed),
    /// Allumer un mode, jusqu'à la fin choisie.
    Activate(String, EndChoice),
    /// Éteindre le mode en service.
    Off,
    /// Ouvrir ou refermer les réglages d'un mode.
    Edit(String),
    Add,
    Name(String),
    /// Autoriser ou non une application dans le mode ouvert.
    Allow(String, bool),
    Scheduled(bool),
    Start(String),
    End(String),
    /// Basculer un jour de la programmation (0 : lundi).
    Day(usize),
    DeleteAsk,
    Delete,
    DeleteCancel,
    /// Passage des alertes critiques d'une application.
    Passage(String, bool),
    /// Le mode qui s'allume pendant un partage d'écran (`None` : aucun).
    Share(ShareChoice),
}

/// Choix du mode du partage d'écran : l'identifiant (`None` : jamais) et
/// son libellé.
#[derive(Debug, Clone, PartialEq)]
pub struct ShareChoice(pub Option<String>, pub String);

impl std::fmt::Display for ShareChoice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.1)
    }
}

/// « Jamais », puis chaque mode.
fn share_choices(modes: &Modes) -> Vec<ShareChoice> {
    std::iter::once(ShareChoice(None, crate::i18n::tr("Jamais").to_string()))
        .chain(
            modes
                .list
                .iter()
                .map(|m| ShareChoice(Some(m.id.clone()), m.label())),
        )
        .collect()
}

/// Fin d'un allumage au menu « Activer… » : le mot de la commande (`1h`,
/// `soir`, aucun) et son libellé.
#[derive(Debug, Clone, PartialEq)]
pub struct EndChoice(pub Option<&'static str>, pub String);

impl std::fmt::Display for EndChoice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.1)
    }
}

/// Les fins proposées : « ce soir » manque le soir (HIG PAT-04).
fn ends() -> Vec<EndChoice> {
    let mut v = vec![EndChoice(
        Some("1h"),
        crate::i18n::tr("Pendant 1 heure").to_string(),
    )];
    if chrono::Timelike::hour(&chrono::Local::now()) < crate::notifications::EVENING_HOUR {
        v.push(EndChoice(
            Some("soir"),
            crate::i18n::tr("Jusqu'à ce soir").to_string(),
        ));
    }
    v.push(EndChoice(
        None,
        crate::i18n::tr("Jusqu'à désactivation").to_string(),
    ));
    v
}

/// Les heures proposées, de quart d'heure en quart d'heure.
fn times() -> Vec<String> {
    (0..24 * 4).map(|q| crate::focus::hhmm(q * 15)).collect()
}

/// La commande qui allume le mode `id` jusqu'à la fin `word`.
fn activate_command(id: &str, word: Option<&str>) -> String {
    match word {
        Some(w) => format!("focus {id} {w}"),
        None => format!("focus {id}"),
    }
}

/// Les applications de la page : celles que connaissent les notifications
/// (décisions, historique, passage), celles qui déclarent en envoyer
/// (`X-GNOME-UsesNotifications`), puis celles qu'un mode autorise sans
/// qu'elles y soient.
fn apps(known: Vec<String>, declared: Vec<String>, modes: &Modes) -> Vec<String> {
    let mut apps = known;
    for k in declared
        .iter()
        .chain(modes.list.iter().flat_map(|m| m.allowed.iter()))
    {
        if !apps.contains(k) {
            apps.push(k.clone());
        }
    }
    apps
}

fn read(history: &[String]) -> State {
    let modes = Modes::load();
    let passage = Passage::load();
    let known = super::notifications::known(&Authorizations::load(), history, &passage)
        .into_iter()
        .map(|(k, _)| k)
        .collect();
    let installed: Vec<Installed> = crate::launch::installed_apps()
        .into_iter()
        .map(|a| Installed {
            id: a.id,
            name: a.name,
            icon: a.icon,
        })
        .collect();
    let notifying = crate::launch::notifying_app_ids();
    let declared = installed
        .iter()
        .filter(|a| notifying.contains(&a.id))
        .map(|a| a.id.clone())
        .collect();
    State {
        apps: apps(known, declared, &modes),
        installed,
        modes,
        passage,
        loaded: true,
        ..Default::default()
    }
}

/// De quoi remplir la page, lu hors du fil de l'interface. Les clés de
/// l'historique sont prises ici : l'historique appartient à l'interface.
pub fn load(app: &App) -> Task<UiMsg> {
    let history: Vec<String> = app.toasts.history.iter().map(passage_key).collect();
    Task::perform(
        async move {
            tokio::task::spawn_blocking(move || read(&history))
                .await
                .unwrap_or_default()
        },
        |s| wrap(Msg::Loaded(s)),
    )
}

/// « 2 applications autorisées · programmé 22:00–07:00, tous les jours » ;
/// `share` : le mode s'allume aussi pendant un partage d'écran.
fn summary(m: &Mode, share: bool) -> String {
    let apps = match m.allowed.len() {
        0 => crate::i18n::tr("Aucune application autorisée").to_string(),
        1 => crate::i18n::tr("1 application autorisée").to_string(),
        n => crate::tr!("{n} applications autorisées", n = n),
    };
    let when = if m.schedule.on {
        crate::tr!("programmé {when}", when = m.schedule.summary())
    } else {
        crate::i18n::tr("à la demande").to_string()
    };
    if share {
        let partage = crate::i18n::tr("pendant un partage d'écran");
        return format!("{apps} · {when} · {partage}");
    }
    format!("{apps} · {when}")
}

impl App {
    /// Le mode `id` est en service.
    fn focus_active(&self, id: &str) -> bool {
        self.toasts.dnd && self.toasts.dnd_mode.as_deref().unwrap_or(DND) == id
    }

    pub(in crate::ui) fn focus_page(&self) -> Element<'_, UiMsg> {
        let ink = self.ink();
        let Some(s) = self.panel.as_ref().map(|p| &p.focus).filter(|s| s.loaded) else {
            return text("Lecture…")
                .font(self.font)
                .size(crate::ui::tokens::ts(13.0))
                .color(ink.dim)
                .into();
        };
        let small = |t: &'static str| {
            text(t)
                .font(self.font)
                .size(crate::ui::tokens::ts(12.0))
                .color(ink.dim)
                .width(Length::Fill)
        };
        let mut col = column![small(
            "Un mode Concentration fait taire les notifications, sauf celles des applications qu'il autorise : elles vont à l'historique sans bulle, et un résumé les propose quand il s'éteint."
        )]
        .spacing(10);
        if !self.toasts.active && !self.preview && !self.sans_bureau {
            col = col.push(
                text("Les notifications sont affichées par un autre démon (wayle, mako…) : les modes Concentration de hyprdesk n'ont pas d'effet.")
                    .font(self.font)
                    .size(crate::ui::tokens::ts(12.0))
                    .color(crate::ui::tone::warning())
                    .width(Length::Fill),
            );
        }
        col = col.push(self.section("En ce moment"));
        col = col.push(self.focus_now(s));
        col = col.push(self.section("Modes"));
        for m in &s.modes.list {
            let open = s.editing.as_deref() == Some(m.id.as_str());
            let share = s.modes.share.as_deref() == Some(m.id.as_str());
            col = col.push(self.focus_mode_row(m, open, share));
            if open {
                col = col.push(self.focus_editor(s, m));
            }
        }
        col = col.push(
            self.focusable(
                button(
                    text("Ajouter un mode")
                        .font(self.font)
                        .size(crate::ui::tokens::ts(13.0)),
                )
                .padding([6, 14])
                .style(button::secondary)
                .on_press(wrap(Msg::Add)),
            ),
        );
        // Allumage pendant un partage d'écran (MLG-479), comme « Lors de la
        // recopie ou du partage de l'écran » de macOS.
        col = col.push(self.section("Allumage automatique"));
        let choices = share_choices(&s.modes);
        let current = choices.iter().find(|c| c.0 == s.modes.share).cloned();
        col = col.push(
            self.field(
                "Pendant un partage d'écran",
                "",
                self.choosable(
                    pick_list(choices, current, |c| wrap(Msg::Share(c)))
                        .font(self.font)
                        .width(Length::Fixed(260.0)),
                ),
            ),
        );
        col = col.push(small(
            "Le mode choisi s'allume quand une application partage ou enregistre l'écran (visioconférence, OBS…) et s'éteint à la fin du partage, sauf si vous l'avez changé entre-temps. Un mode déjà allumé reste en place.",
        ));
        col = col.push(self.section("Alertes critiques"));
        col = col.push(small(
            "Une notification critique traverse le Silence et tous les modes, sauf pour les applications dont le passage est coupé ici.",
        ));
        if s.passage.apps.is_empty() {
            col = col.push(small(
                "Aucune application n'a encore envoyé d'alerte critique.",
            ));
        }
        for (key, granted) in &s.passage.apps {
            let k = key.clone();
            col = col.push(
                self.focus_app_row(s, key, *granted, "Laisser passer", move |on| {
                    wrap(Msg::Passage(k.clone(), on))
                }),
            );
        }
        col.into()
    }

    /// L'état du moment : le mode en service et sa fin, et de quoi l'éteindre.
    fn focus_now<'a>(&'a self, s: &'a State) -> Element<'a, UiMsg> {
        let ink = self.ink();
        let status = if self.toasts.dnd {
            let id = self.toasts.dnd_mode.as_deref().unwrap_or(DND);
            let name = s.modes.get(id).map_or_else(|| id.to_string(), Mode::label);
            match self.toasts.dnd_until {
                None if self.toasts.share_auto => {
                    crate::tr!("« {name} » activé pendant le partage d'écran.", name = name)
                }
                Some(t) => crate::tr!(
                    "« {name} » activé, jusqu’à {hour}.",
                    name = name,
                    hour = crate::notifications::silence_end_label(t)
                ),
                None => crate::tr!("« {name} » activé, jusqu’à désactivation.", name = name),
            }
        } else {
            crate::i18n::tr("Aucun mode activé : les notifications s'affichent.").to_string()
        };
        let mut line = row![
            text(status)
                .font(self.font)
                .size(crate::ui::tokens::ts(13.0))
                .color(ink.fg)
                .width(Length::Fill)
        ]
        .spacing(10)
        .align_y(Alignment::Center);
        if self.toasts.dnd {
            line = line.push(self.focus_off_button());
        }
        // Demandes de silence des applications (`Inhibit`) : tenues tant que
        // l'application les garde.
        let mut col = column![line].spacing(6);
        for (app, reason) in &self.toasts.inhibitors {
            let name = self.focus_app_name(s, app).0;
            let t = if reason.is_empty() {
                crate::tr!("{app} demande le silence.", app = name)
            } else {
                crate::tr!(
                    "{app} demande le silence : {reason}.",
                    app = name,
                    reason = reason
                )
            };
            col = col.push(
                text(t)
                    .font(self.font)
                    .size(crate::ui::tokens::ts(12.0))
                    .color(ink.dim)
                    .width(Length::Fill),
            );
        }
        col.into()
    }

    /// Nom et icône d'une application : ceux de sa notification la plus
    /// récente, sinon ceux de son entrée de bureau, sinon sa clé et la
    /// cloche.
    fn focus_app_name(&self, s: &State, key: &str) -> (String, String) {
        if let Some(n) = self.notifications_app(key) {
            return (card_app(n), self.class_icon_name(n).unwrap_or_default());
        }
        match s.installed.iter().find(|a| a.id == key) {
            Some(a) => (a.name.clone(), a.icon.clone().unwrap_or_default()),
            None => (key.to_string(), String::new()),
        }
    }

    /// « Désactiver » : éteint le mode en service.
    fn focus_off_button(&self) -> Element<'_, UiMsg> {
        self.focusable(
            button(
                text("Désactiver")
                    .font(self.font)
                    .size(crate::ui::tokens::ts(13.0)),
            )
            .padding([6, 14])
            .style(button::secondary)
            .on_press(wrap(Msg::Off)),
        )
    }

    /// Une rangée de mode : son nom et son résumé, puis « Activer… » (ou
    /// « Désactiver », en service) et « Modifier ».
    fn focus_mode_row<'a>(&'a self, m: &'a Mode, open: bool, share: bool) -> Element<'a, UiMsg> {
        let ink = self.ink();
        let active = self.focus_active(&m.id);
        let info = column![
            text(m.label())
                .font(self.title_font())
                .size(crate::ui::tokens::ts(13.0))
                .color(if active { ink.accent } else { ink.fg })
                .wrapping(iced::widget::text::Wrapping::WordOrGlyph),
            text(summary(m, share))
                .font(self.font)
                .size(crate::ui::tokens::ts(12.0))
                .color(ink.dim)
                .wrapping(iced::widget::text::Wrapping::WordOrGlyph),
        ]
        .spacing(2)
        .width(Length::Fill);
        let first: Element<'a, UiMsg> = if active {
            self.focus_off_button()
        } else {
            let id = m.id.clone();
            self.choosable(
                pick_list(ends(), None::<EndChoice>, move |c| {
                    wrap(Msg::Activate(id.clone(), c))
                })
                .placeholder(crate::i18n::tr("Activer…"))
                .font(self.font)
                .width(Length::Fixed(190.0)),
            )
        };
        let edit = self.focusable(
            button(
                text(if open { "Fermer" } else { "Modifier" })
                    .font(self.font)
                    .size(crate::ui::tokens::ts(13.0)),
            )
            .padding([6, 14])
            .style(button::secondary)
            .on_press(wrap(Msg::Edit(m.id.clone()))),
        );
        let controls = row![first, edit].spacing(10).align_y(Alignment::Center);
        // Tiroir étroit ou texte agrandi : les commandes sous le nom, qui
        // garde la largeur (HIG TYP-08).
        if self.panel_width() < 900.0 * crate::ui::tokens::text_growth() {
            return column![info, controls].spacing(6).into();
        }
        row![info, controls]
            .spacing(10)
            .align_y(Alignment::Center)
            .into()
    }

    /// Les réglages d'un mode : son nom (hors « Ne pas déranger »), ses
    /// applications autorisées, sa programmation, sa suppression (modes
    /// ajoutés).
    fn focus_editor<'a>(&'a self, s: &'a State, m: &'a Mode) -> Element<'a, UiMsg> {
        let ink = self.ink();
        let small = |t: &'static str| {
            text(t)
                .font(self.font)
                .size(crate::ui::tokens::ts(12.0))
                .color(ink.dim)
                .width(Length::Fill)
        };
        let heading = |t: &'static str| {
            text(t)
                .font(self.title_font())
                .size(crate::ui::tokens::ts(13.0))
                .color(ink.fg)
        };
        let mut col = column![].spacing(10);
        if m.id != DND {
            // Le nom par défaut d'un mode livré en invite.
            let default = if m.builtin() {
                Mode {
                    name: String::new(),
                    ..m.clone()
                }
                .label()
            } else {
                String::new()
            };
            col = col.push(
                self.field(
                    "Nom",
                    "",
                    self.focusable(
                        text_input(&default, &m.name)
                            .font(self.font)
                            .size(crate::ui::tokens::ts(13.0))
                            .padding(6)
                            .width(Length::Fixed(260.0))
                            .on_input(|v| wrap(Msg::Name(v))),
                    ),
                ),
            );
        }
        col = col.push(heading("Applications autorisées"));
        col = col.push(small(
            "Leurs notifications s'affichent pendant ce mode, comme hors Silence.",
        ));
        if s.apps.is_empty() {
            col = col.push(small(
                "Aucune application n'a encore envoyé de notification.",
            ));
        }
        for key in &s.apps {
            let k = key.clone();
            col = col.push(
                self.focus_app_row(s, key, m.allows(key), "Autoriser", move |on| {
                    wrap(Msg::Allow(k.clone(), on))
                }),
            );
        }
        // Une application installée qui n'a encore rien envoyé.
        let others: Vec<Installed> = s
            .installed
            .iter()
            .filter(|a| !s.apps.contains(&a.id))
            .cloned()
            .collect();
        if !others.is_empty() {
            col = col.push(
                self.choosable(
                    pick_list(others, None::<Installed>, |a| wrap(Msg::AddApp(a)))
                        .placeholder(crate::i18n::tr("Autoriser une autre application…"))
                        .font(self.font)
                        .width(Length::Fixed(260.0)),
                ),
            );
        }
        col = col.push(heading("Programmation"));
        col = col.push(
            self.focusable(
                self.toggle(m.schedule.on)
                    .label(crate::i18n::tr("Activer à heures fixes"))
                    .text_size(13)
                    .font(self.font)
                    .on_toggle(|on| wrap(Msg::Scheduled(on))),
            ),
        );
        if m.schedule.on {
            let label = |t: &'static str| {
                text(t)
                    .font(self.font)
                    .size(crate::ui::tokens::ts(13.0))
                    .color(ink.dim)
            };
            col = col.push(
                row![
                    label("De"),
                    self.choosable(
                        pick_list(times(), Some(crate::focus::hhmm(m.schedule.start)), |t| {
                            wrap(Msg::Start(t))
                        })
                        .font(self.font)
                        .width(Length::Fixed(100.0))
                    ),
                    label("à"),
                    self.choosable(
                        pick_list(times(), Some(crate::focus::hhmm(m.schedule.end)), |t| {
                            wrap(Msg::End(t))
                        })
                        .font(self.font)
                        .width(Length::Fixed(100.0))
                    ),
                ]
                .spacing(10)
                .align_y(Alignment::Center),
            );
            let mut days = row![].spacing(6);
            for (i, day) in DAY_SHORT.iter().enumerate() {
                let on = m.schedule.days & (1 << i) != 0;
                days = days.push(
                    self.focusable(
                        button(text(*day).font(self.font).size(crate::ui::tokens::ts(12.0)))
                            .padding([4, 8])
                            .style(if on {
                                button::primary
                            } else {
                                button::secondary
                            })
                            .on_press(wrap(Msg::Day(i))),
                    ),
                );
            }
            col = col.push(days.wrap());
            if m.schedule.start == m.schedule.end || m.schedule.days == 0 {
                col = col.push(
                    text("Plage vide : choisir des heures différentes et au moins un jour.")
                        .font(self.font)
                        .size(crate::ui::tokens::ts(12.0))
                        .color(crate::ui::tone::warning()),
                );
            } else {
                col = col.push(small(
                    "Le mode s'allume au début de la plage et s'éteint à sa fin ; éteint à la main, il attend la plage suivante.",
                ));
            }
        }
        if !m.builtin() {
            let label = |t: &'static str| text(t).font(self.font).size(crate::ui::tokens::ts(13.0));
            col = col.push(if s.confirm_delete {
                Element::from(
                    row![
                        self.focusable(
                            button(label("Confirmer : supprimer ce mode"))
                                .padding([6, 14])
                                .style(button::danger)
                                .on_press(wrap(Msg::Delete))
                        ),
                        self.focusable(
                            button(label("Annuler"))
                                .padding([6, 14])
                                .style(button::secondary)
                                .on_press(wrap(Msg::DeleteCancel))
                        ),
                    ]
                    .spacing(10),
                )
            } else {
                self.focusable(
                    button(label("Supprimer ce mode"))
                        .padding([6, 14])
                        .style(button::secondary)
                        .on_press(wrap(Msg::DeleteAsk)),
                )
            });
        }
        container(col)
            .padding(iced::Padding::ZERO.left(16).bottom(6))
            .into()
    }

    /// Une application : son icône et son nom (ceux de sa notification la
    /// plus récente ; sinon sa clé et la cloche), puis un interrupteur.
    fn focus_app_row<'a>(
        &'a self,
        s: &State,
        key: &str,
        on: bool,
        label: &'static str,
        toggled: impl Fn(bool) -> UiMsg + 'a,
    ) -> Element<'a, UiMsg> {
        let ink = self.ink();
        let (name, icon) = self.focus_app_name(s, key);
        let name = crate::ui::plugins::bar::surface::truncate(&name, 40);
        row![
            self.icon_or_bell(&icon, 24.0, ink.dim),
            column![
                text(name)
                    .font(self.font)
                    .size(crate::ui::tokens::ts(13.0))
                    .color(if on { ink.fg } else { ink.dim })
                    .wrapping(iced::widget::text::Wrapping::WordOrGlyph)
            ]
            .width(Length::Fill),
            Space::new().width(4),
            self.focusable(
                self.toggle(on)
                    .label(crate::i18n::tr(label))
                    .text_size(13)
                    .font(self.font)
                    .on_toggle(toggled),
            ),
        ]
        .spacing(10)
        .align_y(Alignment::Center)
        .into()
    }

    /// Change le mode ouvert, l'enregistre, et renomme le mode en service
    /// s'il s'agit de lui.
    fn focus_edit(&mut self, change: impl FnOnce(&mut Mode)) -> Task<UiMsg> {
        let Some(p) = self.panel.as_mut() else {
            return Task::none();
        };
        let s = &mut p.focus;
        let Some(id) = s.editing.clone() else {
            return Task::none();
        };
        let Some(m) = s.modes.get_mut(&id) else {
            return Task::none();
        };
        change(m);
        s.modes.save();
        if self.toasts.dnd_mode.as_deref() == Some(id.as_str()) {
            self.toasts.refresh_mode_label();
        }
        Task::none()
    }

    pub(in crate::ui) fn focus_update(&mut self, m: Msg) -> Task<UiMsg> {
        let notifications =
            |cmd: String| Task::done(UiMsg::Control(crate::control::Command::Notifications(cmd)));
        match m {
            Msg::Loaded(mut s) => {
                // Icônes des applications, et la cloche de repli.
                let names: Vec<String> = s
                    .apps
                    .iter()
                    .chain(s.passage.apps.iter().map(|(k, _)| k))
                    .map(|key| self.focus_app_name(&s, key).1)
                    .filter(|icon| !icon.is_empty())
                    .collect();
                let mut wanted: Vec<Task<UiMsg>> = vec![self.want_icon(toasts::ICON)];
                wanted.extend(names.iter().map(|n| self.want_icon(n)));
                if let Some(p) = self.panel.as_mut() {
                    // Le mode ouvert le reste quand la page se relit.
                    s.editing = p
                        .focus
                        .editing
                        .take()
                        .filter(|id| s.modes.get(id).is_some());
                    p.focus = s;
                }
                Task::batch(wanted)
            }
            Msg::AddApp(a) => {
                let icon = a.icon.clone().unwrap_or_default();
                if let Some(p) = self.panel.as_mut()
                    && !p.focus.apps.contains(&a.id)
                {
                    p.focus.apps.push(a.id.clone());
                }
                let key = a.id;
                let edit = self.focus_edit(|m| {
                    if !m.allows(&key) {
                        m.allowed.push(key);
                    }
                });
                if icon.is_empty() {
                    edit
                } else {
                    Task::batch([edit, self.want_icon(&icon)])
                }
            }
            Msg::Activate(id, end) => notifications(activate_command(&id, end.0)),
            Msg::Off => notifications("dnd off".to_string()),
            Msg::Edit(id) => {
                if let Some(p) = self.panel.as_mut() {
                    let s = &mut p.focus;
                    s.editing = (s.editing.as_deref() != Some(id.as_str())).then_some(id);
                    s.confirm_delete = false;
                }
                Task::none()
            }
            Msg::Add => {
                if let Some(p) = self.panel.as_mut() {
                    let s = &mut p.focus;
                    let id = s.modes.add();
                    s.modes.save();
                    s.editing = Some(id);
                    s.confirm_delete = false;
                }
                Task::none()
            }
            Msg::Name(name) => self.focus_edit(|m| m.name = name.replace(['\n', '\r'], " ")),
            Msg::Allow(key, on) => self.focus_edit(|m| {
                m.allowed.retain(|k| *k != key);
                if on {
                    m.allowed.push(key);
                }
            }),
            Msg::Scheduled(on) => self.focus_edit(|m| m.schedule.on = on),
            Msg::Start(t) => self.focus_edit(|m| {
                if let Some(v) = crate::focus::parse_hhmm(&t) {
                    m.schedule.start = v;
                }
            }),
            Msg::End(t) => self.focus_edit(|m| {
                if let Some(v) = crate::focus::parse_hhmm(&t) {
                    m.schedule.end = v;
                }
            }),
            Msg::Day(i) => self.focus_edit(|m| m.schedule.days ^= 1 << i),
            Msg::DeleteAsk => {
                if let Some(p) = self.panel.as_mut() {
                    p.focus.confirm_delete = true;
                }
                Task::none()
            }
            Msg::DeleteCancel => {
                if let Some(p) = self.panel.as_mut() {
                    p.focus.confirm_delete = false;
                }
                Task::none()
            }
            Msg::Delete => {
                let Some(p) = self.panel.as_mut() else {
                    return Task::none();
                };
                let s = &mut p.focus;
                s.confirm_delete = false;
                let Some(id) = s.editing.take() else {
                    return Task::none();
                };
                if s.modes.remove(&id) {
                    s.modes.save();
                }
                // Le mode supprimé était en service : il s'éteint.
                if self.toasts.dnd && self.toasts.dnd_mode.as_deref() == Some(id.as_str()) {
                    return notifications("dnd off".to_string());
                }
                Task::none()
            }
            Msg::Share(c) => {
                if let Some(p) = self.panel.as_mut() {
                    p.focus.modes.share = c.0;
                    p.focus.modes.save();
                }
                Task::none()
            }
            Msg::Passage(key, on) => {
                let passage = Passage::load().set(&key, on);
                passage.save();
                if let Some(p) = self.panel.as_mut() {
                    p.focus.passage = passage;
                }
                Task::none()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commandes_d_allumage() {
        assert_eq!(activate_command("travail", Some("1h")), "focus travail 1h");
        assert_eq!(activate_command(DND, None), "focus dnd");
        let fins: Vec<Option<&str>> = ends().into_iter().map(|e| e.0).collect();
        assert_eq!(fins.first(), Some(&Some("1h")));
        assert_eq!(fins.last(), Some(&None), "jusqu'à désactivation en dernier");
    }

    #[test]
    fn applications_de_la_page() {
        let mut modes = Modes::default();
        modes.get_mut("travail").unwrap().allowed = vec!["b".into(), "c".into()];
        assert_eq!(
            apps(
                vec!["a".into(), "b".into()],
                vec!["d".into(), "a".into()],
                &modes
            ),
            ["a", "b", "d", "c"],
            "connues, déclarées, puis autorisées, sans doublon"
        );
    }

    #[test]
    fn resume_d_un_mode() {
        let mut m = Modes::default().get("nuit").unwrap().clone();
        assert!(summary(&m, false).ends_with(crate::i18n::tr("à la demande")));
        m.schedule.on = true;
        m.allowed = vec!["kitty".into()];
        assert!(summary(&m, false).contains("22:00–07:00"));
        assert!(summary(&m, true).ends_with(crate::i18n::tr("pendant un partage d'écran")));
        let choix = share_choices(&Modes::default());
        assert_eq!(choix[0].0, None, "« Jamais » en tête");
        assert_eq!(choix.len(), 4);
        assert_eq!(times().len(), 96);
    }
}
