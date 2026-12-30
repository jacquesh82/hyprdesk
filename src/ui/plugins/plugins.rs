//! Paquet intégré « Plugins » : ce qui est installé et actif, et comment en
//! ajouter. Deux familles :
//!
//! - les **paquets intégrés** (`BUILTIN`) : compilés avec hyprdesk ; on peut
//!   les couper (`disabled_plugins`), sauf ceux du cœur ;
//! - les **plugins Lua** de widgets et de barre : intégrés, livrés, ou tiers
//!   (installés dans `~/.config/hypr/hyprdesk/widgets/` depuis un fichier, un
//!   dossier ou un dépôt git ; retirés dans `.retired/`, sans destruction).
//!
//! Contrat d'un paquet de réglages : voir `docs/PLUGINS.md`.

use crate::i18n::text;
use iced::widget::{button, column, container, row, text_input};
use iced::{Alignment, Border, Color, Element, Length, Task};

use super::super::etats::Etat;
use super::super::panel::PanelMsg;
use super::super::{App, Msg as UiMsg, color};
use super::{GROUPS, PluginInfo, PluginMsg, presents};
use crate::config::{CORE_PLUGINS, WidgetSource};

pub const INFO: PluginInfo = PluginInfo {
    id: "plugins",
    label: "Installés",
    icon: "application-x-addon",
    summary: "Paquets intégrés et plugins Lua : état, activation, ajout d'un plugin tiers.",
    builtin: true,
};

pub fn wrap(m: Msg) -> UiMsg {
    UiMsg::Panel(PanelMsg::Plugin(PluginMsg::Plugins(m)))
}

/// Onglet de la page Plugins.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Tab {
    /// Paquets intégrés (`BUILTIN`).
    #[default]
    Packages,
    /// Plugins Lua de widgets et de barre, et ajout d'un plugin tiers.
    Widgets,
}

#[derive(Default)]
pub struct State {
    /// Onglet affiché.
    pub tab: Tab,
    /// Source à installer : fichier `.lua`, dossier, ou URL git.
    pub source: String,
    /// Résultat de la dernière installation ou du dernier retrait.
    pub report: Option<Result<String, String>>,
    /// Plugin dont la configuration est dépliée.
    pub configuring: Option<String>,
    /// Saisies en cours (option ou commande → texte).
    pub drafts: std::collections::HashMap<String, String>,
    /// Sources de paquets de la machine (mises à jour) : id, libellé,
    /// relevé et mise à jour de hyprdesk.
    pub update_sources: Vec<(String, String, String, String)>,
    /// Règle polkit « un seul mot de passe par mise à jour » posée (MLG-160) ;
    /// `polkit_busy` : pkexec en cours.
    pub polkit_keep: bool,
    pub polkit_busy: bool,
    pub opt_error: Option<String>,
    /// Plugin tiers en quarantaine, en attente d'accord.
    pub pending: Option<crate::widgets::plugins::Pending>,
}

#[derive(Debug, Clone)]
pub enum Msg {
    /// Change d'onglet.
    Tab(Tab),
    /// Active ou coupe un paquet intégré.
    Package(String, bool),
    Source(String),
    Install,
    /// Plugin mis en quarantaine : relecture et accord avant installation.
    Fetched(Result<crate::widgets::plugins::Pending, String>),
    /// Accord (`true`) ou renoncement pour le plugin en quarantaine.
    Confirm(bool),
    Installed(Result<String, String>),
    /// Retire un plugin tiers (fichier du plugin).
    Retire(std::path::PathBuf),
    /// Déplie ou replie la configuration d'un plugin.
    Configure(String),
    /// Option booléenne d'un plugin.
    OptBool(String, String, bool),
    /// Saisie d'une option (clé de brouillon, texte).
    Draft(String, String),
    /// Option texte ou nombre validée (plugin, option).
    OptSubmit(String, String),
    /// Toutes les options d'un plugin reviennent aux valeurs du plugin.
    OptReset(String),
    /// Commande de mise à jour validée (source, `true` : mise à jour).
    UpdSubmit(String, bool),
    /// Commandes d'une source rendues à hyprdesk.
    UpdReset(String),
    /// Pose ou retire la règle polkit des mises à jour (MLG-160).
    PolkitKeep(bool),
    PolkitDone(bool, Result<(), String>),
}

/// Dossier des plugins de l'utilisateur.
fn user_dir(app: &App) -> std::path::PathBuf {
    crate::widgets::plugins::dirs(
        app.config_path
            .parent()
            .unwrap_or(std::path::Path::new(".")),
    )
    .remove(0)
}

impl App {
    pub(in crate::ui) fn plugins_page(&self) -> Element<'_, UiMsg> {
        let Some(p) = &self.panel else {
            return text("").into();
        };
        let th = &self.cfg.general.theme;
        let (fg, accent) = (color(th.fg, 1.0), color(th.accent, 1.0));
        let dim = self.ink().dim;
        let warn = crate::ui::tone::warning();
        let badge = move |label: &'static str, on: bool| {
            container(
                text(label)
                    .font(self.font)
                    .size(crate::ui::tokens::ts(12.0))
                    .color(if on { accent } else { dim }),
            )
            .padding([2, 8])
            .style(move |_| container::Style {
                border: Border::default().rounded(8).width(1).color(Color {
                    a: 0.5,
                    ..(if on { accent } else { dim })
                }),
                ..Default::default()
            })
        };

        // Paquets intégrés, rangés par thème : les groupes de la navigation
        // (le test `groupes` garantit un groupe unique pour chaque paquet).
        let mut packages = column![].spacing(10);
        for g in GROUPS {
            let mut group = column![].spacing(10);
            for info in g
                .ids
                .iter()
                .filter_map(|id| presents().find(|i| i.id == *id))
            {
                let core = CORE_PLUGINS.contains(&info.id);
                let on = self.cfg.plugin_on(info.id);
                let id = info.id.to_string();
                let switch: Element<'_, UiMsg> = if core {
                    badge(Etat::Coeur.libelle(), true).into()
                } else {
                    self.focusable(
                        self.toggle(on)
                            .named(crate::i18n::tr(info.label))
                            .on_toggle(move |v| wrap(Msg::Package(id.clone(), v))),
                    )
                };
                // Paquet configurable : « Configurer » ouvre sa page de réglages.
                let configure: Element<'_, UiMsg> = if info.id == crate::apptheme::PLUGIN && on {
                    self.focusable(
                        button(
                            text("Configurer")
                                .font(self.font)
                                .size(crate::ui::tokens::ts(12.0)),
                        )
                        .padding([4, 10])
                        .style(button::secondary)
                        .on_press(UiMsg::Control(
                            crate::control::Command::Settings(info.id.into()),
                        )),
                    )
                } else {
                    iced::widget::Space::new().into()
                };
                group = group.push(
                    row![
                        column![
                            row![
                                text(info.label)
                                    .font(self.title_font())
                                    .size(crate::ui::tokens::ts(13.0)),
                                // États de la table des termes (HIG TYP-06, TYP-14).
                                badge(if on { Etat::Active } else { Etat::Inactive }.libelle(), on),
                                badge(Etat::Integre.libelle(), false),
                            ]
                            .spacing(8)
                            .align_y(Alignment::Center),
                            text(info.summary)
                                .font(self.font)
                                .size(crate::ui::tokens::ts(12.0))
                                .color(dim),
                        ]
                        .spacing(3)
                        .width(Length::Fill),
                        configure,
                        switch,
                    ]
                    .spacing(12)
                    .align_y(Alignment::Center),
                );
            }
            packages = packages.push(self.section(g.label));
            packages = packages.push(group);
        }

        // Plugins Lua (et widgets intégrés), rangés par origine : intégrés
        // (compilés avec hyprdesk), livrés (Lua embarqué) et tiers (installés).
        let user = user_dir(self);
        let mut integres: Vec<Element<'_, UiMsg>> = Vec::new();
        let mut livres: Vec<Element<'_, UiMsg>> = Vec::new();
        let mut tiers: Vec<Element<'_, UiMsg>> = Vec::new();
        for t in crate::widgets::offerts(&self.cfg.catalog) {
            let active = self.cfg.widgets.iter().any(|w| w.type_id == t.id);
            let (origin, path, bucket) = match &t.source {
                WidgetSource::Builtin => (Etat::Integre.libelle(), None, &mut integres),
                WidgetSource::Bundled => (Etat::Livre.libelle(), None, &mut livres),
                WidgetSource::Plugin(path) => {
                    (Etat::Tiers.libelle(), Some(path.clone()), &mut tiers)
                }
            };
            let mut head = row![
                text(t.name.clone())
                    .font(self.title_font())
                    .size(crate::ui::tokens::ts(13.0)),
                badge(
                    if active { Etat::Active } else { Etat::Inactive }.libelle(),
                    active
                ),
                badge(origin, false),
            ]
            .spacing(8)
            .align_y(Alignment::Center);
            if t.error.is_some() {
                head = head.push(
                    text(Etat::EnErreur.libelle())
                        .font(self.font)
                        .size(crate::ui::tokens::ts(12.0))
                        .color(warn),
                );
            }
            let mut info = column![head].spacing(3).width(Length::Fill);
            let detail = match (&t.error, &path) {
                (Some(e), _) => e.clone(),
                (None, Some(p)) => format!("{} — {}", t.description, p.display()),
                (None, None) => t.description.clone(),
            };
            info = info.push(
                text(detail)
                    .font(self.font)
                    .size(crate::ui::tokens::ts(12.0))
                    .color(dim),
            );
            let mut line = row![info].spacing(12).align_y(Alignment::Center);
            if let Some(path) = path.filter(|p| p.starts_with(&user)) {
                line = line.push(
                    self.focusable(
                        button(
                            text("Retirer")
                                .font(self.font)
                                .size(crate::ui::tokens::ts(12.0)),
                        )
                        .padding([4, 10])
                        .style(button::secondary)
                        .on_press(wrap(Msg::Retire(path))),
                    ),
                );
            }
            let configurable = !t.options.is_empty() || t.id == "updates";
            if configurable && t.error.is_none() {
                let open = p.plugins.configuring.as_deref() == Some(t.id.as_str());
                line = line.push(
                    self.focusable(
                        button(
                            text(if open { "Fermer" } else { "Configurer" })
                                .font(self.font)
                                .size(crate::ui::tokens::ts(12.0)),
                        )
                        .padding([4, 10])
                        .style(button::secondary)
                        .on_press(wrap(Msg::Configure(t.id.clone()))),
                    ),
                );
            }
            // Un interrupteur sur chaque ligne, comme dans Widgets → Disponibles :
            // grisé quand le widget ne s'allume pas d'un clic (command / lua sans
            // déclaration dans hyprdesk.lua, plugin en erreur).
            if t.error.is_none() && (t.toggleable || active) {
                let id = t.id.clone();
                line = line.push(self.focusable(self.toggle(active).named(&t.name).on_toggle(
                    move |v| super::widgets::wrap(super::widgets::Msg::WidgetToggle(id.clone(), v)),
                )));
            } else {
                line = line.push(self.toggle(active).named(&t.name));
            }
            bucket.push(line.into());
            if p.plugins.configuring.as_deref() == Some(t.id.as_str()) {
                bucket.push(self.plugin_config(t));
            }
        }
        // Sections sans contenu (aucun plugin tiers installé) : passées.
        let mut lua = column![].spacing(10);
        for (title, items) in [("Intégrés", integres), ("Livrés", livres), ("Tiers", tiers)] {
            if items.is_empty() {
                continue;
            }
            lua = lua.push(self.section(title));
            lua = lua.push(column(items).spacing(10));
        }

        // Ajouter un plugin tiers.
        let mut add = column![
            row![
                text_input(
                    crate::i18n::tr("fichier .lua, dossier, ou https://…git"),
                    &p.plugins.source
                )
                .font(self.font)
                .on_input(|v| wrap(Msg::Source(v)))
                .on_submit(wrap(Msg::Install))
                .padding(8)
                .width(Length::Fill),
                self.focusable_when(
                    button(
                        text("Installer")
                            .font(self.font)
                            .size(crate::ui::tokens::ts(13.0))
                    )
                    .padding([6, 14])
                    .on_press_maybe(
                        (!p.plugins.source.trim().is_empty()).then(|| wrap(Msg::Install))
                    ),
                    !p.plugins.source.trim().is_empty()
                ),
            ]
            .spacing(10)
            .align_y(Alignment::Center),
            row![
                self.focusable(
                    button(
                        text("Ouvrir le dossier des plugins")
                            .font(self.font)
                            .size(crate::ui::tokens::ts(12.0))
                    )
                    .padding([4, 10])
                    .style(button::secondary)
                    .on_press(super::widgets::wrap(super::widgets::Msg::OpenWidgetDir))
                ),
                self.focusable(
                    button(
                        text("Rechercher de nouveaux plugins")
                            .font(self.font)
                            .size(crate::ui::tokens::ts(12.0))
                    )
                    .padding([4, 10])
                    .style(button::secondary)
                    .on_press(super::widgets::wrap(super::widgets::Msg::RescanWidgets))
                ),
            ]
            .spacing(10),
        ]
        .spacing(10);
        if let Some(r) = &p.plugins.report {
            add = add.push(match r {
                Ok(m) => text(m.clone())
                    .font(self.font)
                    .size(crate::ui::tokens::ts(12.0))
                    .color(accent),
                Err(e) => text(e.clone())
                    .font(self.font)
                    .size(crate::ui::tokens::ts(12.0))
                    .color(warn),
            });
        }
        if let Some(q) = &p.plugins.pending {
            let mut card =
                column![
                text(crate::tr!("Relire « {name} » avant de l'installer", name = q.name))
                    .font(self.ui_font(iced::font::Weight::Medium))
                    .size(crate::ui::tokens::ts(13.0))
                    .color(fg),
                text(crate::i18n::tr(
                    "Un plugin s'exécute avec vos droits : il peut lire vos fichiers et lancer des \
                     commandes. N'installez que le code d'un auteur que vous connaissez.",
                ))
                .font(self.font)
                .size(crate::ui::tokens::ts(12.0))
                .color(warn),
                text(crate::tr!("Source : {s}", s = q.source))
                    .font(self.font)
                    .size(crate::ui::tokens::ts(12.0))
                    .color(dim),
            ]
                .spacing(6);
            if let Some(c) = &q.commit {
                card = card.push(
                    text(crate::tr!("Commit : {c}", c = c))
                        .font(iced::Font::MONOSPACE)
                        .size(crate::ui::tokens::ts(12.0))
                        .color(dim),
                );
            }
            card = card
                .push(
                    text(crate::tr!(
                        "SHA-256 du point d'entrée : {h} — {n} fichier(s) Lua",
                        h = q.digest,
                        n = q.lua_files
                    ))
                    .font(iced::Font::MONOSPACE)
                    .size(crate::ui::tokens::ts(11.0))
                    .color(dim),
                )
                .push(
                    container(
                        text(q.preview.clone())
                            .font(iced::Font::MONOSPACE)
                            .size(crate::ui::tokens::ts(11.0))
                            .color(fg),
                    )
                    .padding(8)
                    .width(Length::Fill)
                    .style(move |_| container::Style {
                        background: Some(Color { a: 0.06, ..fg }.into()),
                        border: Border::default().rounded(8),
                        ..Default::default()
                    }),
                )
                .push(
                    row![
                        self.focusable(
                            button(
                                text("Installer ce code")
                                    .font(self.font)
                                    .size(crate::ui::tokens::ts(13.0))
                            )
                            .padding([6, 14])
                            .on_press(wrap(Msg::Confirm(true)))
                        ),
                        self.focusable(
                            button(
                                text("Annuler")
                                    .font(self.font)
                                    .size(crate::ui::tokens::ts(13.0))
                            )
                            .padding([6, 14])
                            .style(button::secondary)
                            .on_press(wrap(Msg::Confirm(false)))
                        ),
                    ]
                    .spacing(10),
                );
            add = add.push(card);
        }

        // Onglets : paquets intégrés | plugins de widget de barre.
        let tab_button = |label: String, tab: Tab| {
            let active = p.plugins.tab == tab;
            self.focusable(
                button(
                    text(label)
                        .size(crate::ui::tokens::ts(13.0))
                        .font(self.ui_font(iced::font::Weight::Medium)),
                )
                .padding([8, 14])
                .on_press(wrap(Msg::Tab(tab)))
                .style(move |_, status| button::Style {
                    background: if active {
                        Some(Color { a: 0.16, ..accent }.into())
                    } else if matches!(status, button::Status::Hovered | button::Status::Pressed) {
                        Some(Color { a: 0.07, ..fg }.into())
                    } else {
                        None
                    },
                    text_color: if active { accent } else { fg },
                    border: Border::default().rounded(11),
                    ..Default::default()
                }),
            )
        };
        let tabs = row![
            tab_button(
                crate::tr!("Paquets intégrés ({n})", n = presents().count()),
                Tab::Packages
            ),
            tab_button(
                crate::tr!(
                    "Plugins de widget de barre ({n})",
                    n = crate::widgets::offerts(&self.cfg.catalog).count()
                ),
                Tab::Widgets
            ),
        ]
        .spacing(6);

        let body: Element<'_, UiMsg> = match p.plugins.tab {
            Tab::Packages => column![
                self.section("Paquets intégrés"),
                text(
                    "Compilés avec hyprdesk. Couper un paquet le retire des réglages et coupe sa \
                     fonction (barre, lanceur, règles de workspaces…)."
                )
                .font(self.font)
                .size(crate::ui::tokens::ts(12.0))
                .color(dim),
                packages,
            ]
            .spacing(14)
            .into(),
            Tab::Widgets => column![
                self.section("Plugins de widget de barre"),
                lua,
                // Plugin tiers : configuration avancée.
                self.adv("Ajouter un plugin tiers", || column![
                    text(crate::tr!(
                        "Un plugin Lua (fichier, dossier avec init.lua, ou dépôt git) est installé \
                             dans {p0} ; il apparaît aussitôt ci-dessus et dans Widgets.",
                        p0 = user.display()
                    ))
                    .font(self.font)
                    .size(crate::ui::tokens::ts(12.0))
                    .color(dim),
                    add,
                ]
                .spacing(14)),
            ]
            .spacing(14)
            .into(),
        };

        column![tabs, body].spacing(6).into()
    }

    /// Configuration d'un plugin : ses options (valeur réglée, sinon celle
    /// du plugin) ; pour les mises à jour, les commandes de chaque source.
    fn plugin_config<'a>(&'a self, t: &'a crate::config::WidgetType) -> Element<'a, UiMsg> {
        use crate::tiling::OptValue;
        let Some(p) = &self.panel else {
            return column![].into();
        };
        let fg = color(self.cfg.general.theme.fg, 1.0);
        let dim = self.ink().dim;
        let set = self.cfg.general.plugin_options.get(&t.id);
        let mut col = column![].spacing(8);
        for (k, default) in &t.options {
            let cur = set.and_then(|m| m.get(k)).unwrap_or(default);
            let label = text(k.replace('_', " "))
                .font(self.font)
                .size(crate::ui::tokens::ts(13.0))
                .width(Length::Fill);
            let field: Element<'_, UiMsg> = match cur {
                OptValue::Bool(b) => {
                    let (id, key) = (t.id.clone(), k.clone());
                    self.focusable(
                        self.toggle(*b)
                            .named(k.replace('_', " "))
                            .on_toggle(move |v| wrap(Msg::OptBool(id.clone(), key.clone(), v))),
                    )
                }
                other => {
                    let dk = format!("opt:{}:{k}", t.id);
                    let shown = p
                        .plugins
                        .drafts
                        .get(&dk)
                        .cloned()
                        .unwrap_or_else(|| other.display());
                    let (id, key) = (t.id.clone(), k.clone());
                    text_input(&default.display(), &shown)
                        .font(self.font)
                        .size(crate::ui::tokens::ts(13.0))
                        .padding(6)
                        .width(220)
                        .on_input(move |v| wrap(Msg::Draft(dk.clone(), v)))
                        .on_submit(wrap(Msg::OptSubmit(id, key)))
                        .into()
                }
            };
            col = col.push(row![label, field].spacing(10).align_y(Alignment::Center));
        }
        if !t.options.is_empty() {
            col = col.push(
                row![
                    text(crate::i18n::tr(
                        "Valider un texte avec Entrée. Ces réglages valent pour chaque \
                         instance du plugin, sauf les options écrites dans hyprdesk.lua."
                    ))
                    .font(self.font)
                    .size(crate::ui::tokens::ts(12.0))
                    .color(dim)
                    .width(Length::Fill),
                    self.focusable(
                        button(
                            text("Valeurs du plugin")
                                .font(self.font)
                                .size(crate::ui::tokens::ts(12.0))
                        )
                        .padding([3, 8])
                        .style(button::text)
                        .on_press(wrap(Msg::OptReset(t.id.clone())))
                    ),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
            );
        }
        if t.id == "updates" {
            let keep = self
                .toggle(p.plugins.polkit_keep)
                .named(crate::i18n::tr("Un seul mot de passe par mise à jour"));
            let keep = if p.plugins.polkit_busy {
                Element::from(keep)
            } else {
                self.focusable(keep.on_toggle(|v| wrap(Msg::PolkitKeep(v))))
            };
            // Règle polkit posée dans /etc : avancé.
            col = col.push(self.adv("Règle polkit d'un seul mot de passe", || {
                column![
                    row![
                        text(crate::i18n::tr("Un seul mot de passe par mise à jour"))
                            .font(self.font)
                            .size(crate::ui::tokens::ts(13.0))
                            .width(Length::Fill),
                        keep,
                    ]
                    .spacing(10)
                    .align_y(Alignment::Center),
                    text(crate::i18n::tr(
                        "Règle polkit : pendant 5 minutes, les étapes d'une même mise à jour \
                     (pacman, apt-get, dnf, zypper, appelés par pkexec, aussi par yay ou paru) \
                     ne redemandent pas le mot de passe. Toute autre commande le redemande. \
                     Posée dans /etc/polkit-1/rules.d (mot de passe demandé une fois).",
                    ))
                    .font(self.font)
                    .size(crate::ui::tokens::ts(12.0))
                    .color(dim),
                ]
                .spacing(8)
            }));
            col = col.push(
                text(crate::i18n::tr("Commandes utilisées"))
                    .font(self.title_font())
                    .size(crate::ui::tokens::ts(13.0)),
            );
            col = col.push(
                text(crate::i18n::tr(
                    "Relevé : sans droits, une ligne par paquet. Mise à jour : non interactive \
                     (pkexec pour les droits). Vide : la commande de hyprdesk. Journal : \
                     ~/.local/state/hyprdesk/updates.log.",
                ))
                .font(self.font)
                .size(crate::ui::tokens::ts(12.0))
                .color(dim),
            );
            let over = &self.cfg.general.update_commands;
            for (id, label, check, upgrade) in &p.plugins.update_sources {
                let (oc, ou) = over.get(id).cloned().unwrap_or_default();
                let field = |upgrade_cmd: bool, default: &str, set: &str| {
                    let dk = format!("upd:{id}:{upgrade_cmd}");
                    let shown = p
                        .plugins
                        .drafts
                        .get(&dk)
                        .cloned()
                        .unwrap_or_else(|| set.to_string());
                    let hint = if default.is_empty() {
                        crate::i18n::tr("aucune : comprise dans une autre étape").to_string()
                    } else {
                        default.to_string()
                    };
                    text_input(&hint, &shown)
                        .font(iced::Font::MONOSPACE)
                        .size(crate::ui::tokens::ts(12.0))
                        .padding(6)
                        .width(Length::Fill)
                        .on_input(move |v| wrap(Msg::Draft(dk.clone(), v)))
                        .on_submit(wrap(Msg::UpdSubmit(id.clone(), upgrade_cmd)))
                };
                col = col.push(
                    row![
                        text(crate::i18n::tr(label))
                            .font(self.font)
                            .size(crate::ui::tokens::ts(13.0))
                            .width(Length::Fill),
                        self.focusable(
                            button(
                                text("Commandes de hyprdesk")
                                    .font(self.font)
                                    .size(crate::ui::tokens::ts(12.0))
                            )
                            .padding([3, 8])
                            .style(button::text)
                            .on_press(wrap(Msg::UpdReset(id.clone())))
                        ),
                    ]
                    .align_y(Alignment::Center),
                );
                col = col.push(
                    row![
                        text(crate::i18n::tr("relevé"))
                            .font(self.font)
                            .size(crate::ui::tokens::ts(12.0))
                            .color(dim)
                            .width(90),
                        field(false, check, &oc)
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center),
                );
                col = col.push(
                    row![
                        text(crate::i18n::tr("mise à jour"))
                            .font(self.font)
                            .size(crate::ui::tokens::ts(12.0))
                            .color(dim)
                            .width(90),
                        field(true, upgrade, &ou)
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center),
                );
            }
            if p.plugins.update_sources.is_empty() {
                col = col.push(
                    text(crate::i18n::tr("aucune source de paquets reconnue"))
                        .font(self.font)
                        .size(crate::ui::tokens::ts(12.0))
                        .color(dim),
                );
            }
        }
        if let Some(e) = &p.plugins.opt_error {
            col = col.push(
                text(e.clone())
                    .font(self.font)
                    .size(crate::ui::tokens::ts(12.0))
                    .color(crate::ui::tone::warning()),
            );
        }
        container(col)
            .padding(12)
            .width(Length::Fill)
            .style(move |_| container::Style {
                border: iced::Border::default()
                    .rounded(10)
                    .width(1)
                    .color(Color { a: 0.15, ..fg }),
                ..Default::default()
            })
            .into()
    }

    /// Enregistre une option de plugin (et recharge : les plugins relisent leurs options).
    fn set_plugin_option(
        &mut self,
        plugin: &str,
        key: &str,
        v: Option<crate::tiling::OptValue>,
    ) -> Task<UiMsg> {
        let mut all = self
            .settings
            .plugin_options
            .clone()
            .unwrap_or_else(|| self.cfg.general.plugin_options.clone());
        let m = all.entry(plugin.to_string()).or_default();
        match v {
            Some(v) => {
                m.insert(key.to_string(), v);
            }
            None => {
                m.remove(key);
            }
        }
        all.retain(|_, m| !m.is_empty());
        self.settings.plugin_options = Some(all);
        let applied = self.apply();
        Task::batch([applied, self.commit_reload()])
    }

    pub(in crate::ui) fn plugins_update(&mut self, msg: Msg) -> Task<UiMsg> {
        use crate::tiling::OptValue;
        match msg {
            Msg::Configure(id) => {
                let Some(p) = self.panel.as_mut() else {
                    return Task::none();
                };
                p.plugins.drafts.clear();
                p.plugins.opt_error = None;
                if p.plugins.configuring.as_deref() == Some(id.as_str()) {
                    p.plugins.configuring = None;
                    return Task::none();
                }
                if id == "updates" {
                    p.plugins.polkit_keep = crate::updates::polkit_keep();
                    p.plugins.update_sources = crate::updates::sources()
                        .into_iter()
                        .map(|s| {
                            (
                                s.id.to_string(),
                                s.label.to_string(),
                                crate::updates::shown(&s.check),
                                crate::updates::shown(&s.upgrade),
                            )
                        })
                        .collect();
                }
                p.plugins.configuring = Some(id);
                Task::none()
            }
            Msg::OptBool(plugin, key, v) => {
                self.set_plugin_option(&plugin, &key, Some(OptValue::Bool(v)))
            }
            Msg::Draft(k, v) => {
                if let Some(p) = self.panel.as_mut() {
                    p.plugins.drafts.insert(k, v);
                    p.plugins.opt_error = None;
                }
                Task::none()
            }
            Msg::OptSubmit(plugin, key) => {
                let dk = format!("opt:{plugin}:{key}");
                let Some(raw) = self
                    .panel
                    .as_mut()
                    .and_then(|p| p.plugins.drafts.remove(&dk))
                else {
                    return Task::none();
                };
                let default = self
                    .cfg
                    .catalog
                    .iter()
                    .find(|t| t.id == plugin)
                    .and_then(|t| t.options.iter().find(|(k, _)| *k == key))
                    .map(|(_, v)| v.clone());
                let raw = raw.trim().to_string();
                let v = match default {
                    _ if raw.is_empty() => None,
                    Some(OptValue::Num(_)) => match raw.replace(',', ".").parse::<f64>() {
                        Ok(n) if n.is_finite() => Some(OptValue::Num(n)),
                        _ => {
                            if let Some(p) = self.panel.as_mut() {
                                p.plugins.opt_error =
                                    Some(crate::tr!("« {v} » : un nombre est attendu", v = raw));
                            }
                            return Task::none();
                        }
                    },
                    _ => Some(OptValue::Str(raw)),
                };
                self.set_plugin_option(&plugin, &key, v)
            }
            Msg::OptReset(plugin) => {
                let mut all = self
                    .settings
                    .plugin_options
                    .clone()
                    .unwrap_or_else(|| self.cfg.general.plugin_options.clone());
                all.remove(&plugin);
                self.settings.plugin_options = Some(all);
                if let Some(p) = self.panel.as_mut() {
                    p.plugins.drafts.clear();
                }
                let applied = self.apply();
                Task::batch([applied, self.commit_reload()])
            }
            Msg::UpdSubmit(source, upgrade) => {
                let dk = format!("upd:{source}:{upgrade}");
                let Some(raw) = self
                    .panel
                    .as_mut()
                    .and_then(|p| p.plugins.drafts.remove(&dk))
                else {
                    return Task::none();
                };
                let mut all = self
                    .settings
                    .update_commands
                    .clone()
                    .unwrap_or_else(|| self.cfg.general.update_commands.clone());
                let e = all.entry(source).or_default();
                if upgrade {
                    e.1 = raw.trim().to_string();
                } else {
                    e.0 = raw.trim().to_string();
                }
                all.retain(|_, (c, u)| !c.is_empty() || !u.is_empty());
                self.settings.update_commands = Some(all);
                self.commit()
            }
            Msg::UpdReset(source) => {
                let mut all = self
                    .settings
                    .update_commands
                    .clone()
                    .unwrap_or_else(|| self.cfg.general.update_commands.clone());
                all.remove(&source);
                self.settings.update_commands = Some(all);
                if let Some(p) = self.panel.as_mut() {
                    p.plugins
                        .drafts
                        .retain(|k, _| !k.starts_with(&format!("upd:{source}:")));
                }
                self.commit()
            }
            Msg::PolkitKeep(on) => {
                let Some(p) = self.panel.as_mut() else {
                    return Task::none();
                };
                p.plugins.polkit_busy = true;
                p.plugins.opt_error = None;
                Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || crate::updates::set_polkit_keep(on))
                            .await
                            .unwrap_or_else(|e| Err(e.to_string()))
                    },
                    move |r| wrap(Msg::PolkitDone(on, r)),
                )
            }
            Msg::PolkitDone(on, r) => {
                if let Some(p) = self.panel.as_mut() {
                    p.plugins.polkit_busy = false;
                    match r {
                        Ok(()) => p.plugins.polkit_keep = on,
                        Err(e) => {
                            p.plugins.polkit_keep = crate::updates::polkit_keep();
                            p.plugins.opt_error = Some(e);
                        }
                    }
                }
                Task::none()
            }
            Msg::Tab(tab) => {
                if let Some(p) = self.panel.as_mut() {
                    p.plugins.tab = tab;
                }
                Task::none()
            }
            Msg::Package(id, on) => {
                let mut set = self
                    .settings
                    .disabled_plugins
                    .clone()
                    .unwrap_or_else(|| self.cfg.general.disabled_plugins.clone());
                if on {
                    set.remove(&id);
                } else {
                    set.insert(id);
                }
                self.settings.disabled_plugins = Some(set);
                self.commit()
            }
            Msg::Source(v) => {
                if let Some(p) = self.panel.as_mut() {
                    p.plugins.source = v;
                    p.plugins.report = None;
                }
                Task::none()
            }
            Msg::Install => {
                let Some(source) = self.panel.as_ref().map(|p| p.plugins.source.clone()) else {
                    return Task::none();
                };
                let dest = user_dir(self);
                if let Some(old) = self.panel.as_mut().and_then(|p| p.plugins.pending.take()) {
                    crate::widgets::plugins::discard(&old);
                }
                Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || {
                            crate::widgets::plugins::fetch(&source, &dest)
                        })
                        .await
                        .map_err(|e| e.to_string())
                        .and_then(|r| r)
                    },
                    |r| wrap(Msg::Fetched(r)),
                )
            }
            Msg::Fetched(r) => {
                if let Some(p) = self.panel.as_mut() {
                    match r {
                        Ok(q) => {
                            p.plugins.report = None;
                            p.plugins.pending = Some(q);
                        }
                        Err(e) => p.plugins.report = Some(Err(e)),
                    }
                }
                Task::none()
            }
            Msg::Confirm(yes) => {
                let Some(q) = self.panel.as_mut().and_then(|p| p.plugins.pending.take()) else {
                    return Task::none();
                };
                if !yes {
                    crate::widgets::plugins::discard(&q);
                    if let Some(p) = self.panel.as_mut() {
                        p.plugins.report =
                            Some(Ok(crate::i18n::tr("Installation annulée.").into()));
                    }
                    return Task::none();
                }
                let dest = user_dir(self);
                Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || {
                            crate::widgets::plugins::confirm(&q, &dest)
                        })
                        .await
                        .map_err(|e| e.to_string())
                        .and_then(|r| r)
                    },
                    |r| wrap(Msg::Installed(r)),
                )
            }
            Msg::Installed(r) => {
                let ok = r.is_ok();
                if let Some(p) = self.panel.as_mut() {
                    if ok {
                        p.plugins.source.clear();
                    }
                    p.plugins.report = Some(r.map(|n| crate::tr!("« {n} » installé.", n = n)));
                }
                // Relire la config : le nouveau plugin entre au catalogue.
                if ok {
                    Task::done(UiMsg::ConfigChanged)
                } else {
                    Task::none()
                }
            }
            Msg::Retire(path) => {
                let r = crate::widgets::plugins::retire(&path, &user_dir(self));
                let ok = r.is_ok();
                if let Some(p) = self.panel.as_mut() {
                    p.plugins.report =
                        Some(r.map(|t| crate::tr!("Retiré, gardé dans {dir}.", dir = t.display())));
                }
                if ok {
                    Task::done(UiMsg::ConfigChanged)
                } else {
                    Task::none()
                }
            }
        }
    }
}
