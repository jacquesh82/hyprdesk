//! Paquet intégré « Workspaces » : Nombre de workspaces permanents, affectation des applications.
//!
//! Contrat d'un paquet de réglages : voir `docs/PLUGINS.md`.

use crate::i18n::text;
use iced::widget::{button, column, pick_list, radio, row, text_input};
use iced::{Alignment, Background, Border, Color, Element, Length, Task};

use super::super::panel::{Panel, PanelMsg};
use super::super::{App, Msg as UiMsg, color};
use super::{PluginInfo, PluginMsg};
use crate::config::Origin;

pub const INFO: PluginInfo = PluginInfo {
    id: "workspaces",
    label: "Workspaces",
    icon: "workspace-switcher",
    summary: "Nombre de workspaces permanents, affectation des applications.",
    builtin: true,
};

/// Message de ce paquet, enveloppé pour l'application.
/// Onglets du paquet.
pub const TABS: &[super::SubTab] = &[
    ("ecrans", "Nombre et écrans"),
    ("selecteur", "Sélecteur"),
    ("applications", "Applications"),
];

pub fn wrap(m: Msg) -> UiMsg {
    UiMsg::Panel(PanelMsg::Plugin(PluginMsg::Workspaces(m)))
}

/// État propre à ce paquet, porté par le tiroir des réglages.
pub struct State {
    pub assign_filter: String,
    pub assign_target: String,
    pub assign_silent: bool,
    /// Règles de workspace actives de hyprland.lua : (ligne, texte).
    pub foreign_rules: Vec<(usize, String)>,
}

/// Règles de workspace posées par hyprland.lua (lues hors du fil de l'interface).
pub fn load_foreign(config_path: std::path::PathBuf) -> Task<UiMsg> {
    Task::perform(
        async move {
            tokio::task::spawn_blocking(move || {
                let src =
                    std::fs::read_to_string(crate::session_start::hyprland_path(&config_path))
                        .unwrap_or_default();
                let lines: Vec<&str> = src.lines().collect();
                crate::hyprcheck::workspace_rules(&src)
                    .into_iter()
                    .map(|(n, _, _)| (n + 1, lines[n].trim().to_string()))
                    .collect::<Vec<_>>()
            })
            .await
            .unwrap_or_default()
        },
        |l| wrap(Msg::Foreign(l)),
    )
}

impl Default for State {
    fn default() -> Self {
        State {
            assign_filter: String::new(),
            assign_target: "1".into(),
            foreign_rules: Vec::new(),
            assign_silent: true,
        }
    }
}

#[derive(Debug, Clone)]
pub enum Msg {
    Foreign(Vec<(usize, String)>),
    /// Nombre de workspaces permanents (`None` : laissé à Hyprland).
    WsCount(Option<u8>),
    AssignFilter(String),
    /// Workspace proposé pour la prochaine affectation.
    AssignTarget(String),
    AssignSilent(bool),
    AddAssign(crate::config::AppMatch),
    /// Change le workspace d'une affectation des réglages.
    AssignWorkspace(usize, String),
    AssignRuleSilent(usize, bool),
    RemoveAssign(usize),
    /// Écran d'un workspace : connecteur, `primary`, ou `None` (automatique).
    WsMonitor(String, Option<String>),
    /// Écran dédié : n'accueille que ses workspaces.
    Dedicated(String, bool),
    /// Style du sélecteur de workspaces dans la barre.
    Selector(crate::config::WsSelector),
}

/// Workspace d'une affectation : « 3 », ou « DP-4~3 » montré « DP-4 · 3 ».
#[derive(Debug, Clone, PartialEq)]
struct WsTarget(String);

impl std::fmt::Display for WsTarget {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match crate::univers::split(&self.0) {
            Some((screen, n)) => write!(f, "{screen} · {n}"),
            None => f.write_str(&self.0),
        }
    }
}

/// Choix d'écran d'un workspace.
#[derive(Debug, Clone, PartialEq)]
pub struct ScreenChoice {
    value: Option<String>,
    label: String,
}

impl std::fmt::Display for ScreenChoice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.label)
    }
}

impl App {
    /// Écran de chaque workspace : automatique, l'écran principal, ou un écran.
    fn workspace_screens(&self) -> Element<'_, UiMsg> {
        let g = &self.cfg.general;
        let dim = self.ink().dim;
        let mut choices = vec![
            ScreenChoice {
                value: None,
                label: crate::i18n::tr("Automatique").into(),
            },
            ScreenChoice {
                value: Some("primary".into()),
                label: crate::i18n::tr("Écran principal").into(),
            },
        ];
        for m in &self.monitors {
            choices.push(ScreenChoice {
                value: Some(m.name.clone()),
                label: m.name.clone(),
            });
        }
        // Ce que l'utilisateur a déclaré, pas le placement calculé : avec un
        // écran dédié, celui-ci range aussi 1 à 10 sur l'écran principal.
        let declared = &g.workspace_monitors_declared;
        let upto = g.workspaces.unwrap_or(10).max(1) as usize;
        let mut names: Vec<String> = (1..=upto).map(|i| i.to_string()).collect();
        for w in declared.values().flatten() {
            if !names.contains(w) {
                names.push(w.clone());
            }
        }
        let current = |ws: &str| {
            declared
                .iter()
                .find(|(_, l)| l.iter().any(|w| w == ws))
                .map(|(m, _)| m.clone())
        };
        // Deux par ligne quand elles tiennent, sinon une : la liste passait
        // sous la suivante et sa flèche sur le texte. La case du libellé suit
        // le texte agrandi (HIG TYP-08).
        let label_w = 110.0 * crate::ui::tokens::text_growth();
        let per_row = if self.detail_width() >= 2.0 * (label_w + 8.0 + 170.0) + 16.0 {
            2
        } else {
            1
        };
        let rows = names.chunks(per_row).map(|pair| {
            row(pair.iter().map(|ws| {
                let now = current(ws);
                let selected = choices.iter().find(|c| c.value == now).cloned();
                let w = ws.clone();
                row![
                    text(crate::tr!("Workspace {ws}", ws = ws))
                        .font(self.font)
                        .size(crate::ui::tokens::ts(13.0))
                        .width(label_w)
                        .wrapping(iced::widget::text::Wrapping::WordOrGlyph),
                    self.choosable(
                        pick_list(choices.clone(), selected, move |c: ScreenChoice| {
                            wrap(Msg::WsMonitor(w.clone(), c.value))
                        })
                        .font(self.font)
                        .width(170)
                    ),
                ]
                .spacing(8)
                .align_y(iced::Alignment::Center)
                .width(Length::Fill)
                .into()
            }))
            .spacing(16)
            .into()
        });
        // Workspaces attribués au-delà des permanents (MLG-140) : dits comme
        // tels, sinon la liste semble contredire le nombre choisi.
        let extras: Vec<Element<'_, UiMsg>> = names
            .iter()
            .skip(upto)
            .map(|ws| {
                let screen = current(ws).unwrap_or_default();
                let screen = if screen == "primary" {
                    crate::i18n::tr("l'écran principal").to_string()
                } else {
                    screen
                };
                text(crate::tr!(
                    "Workspace {ws} : hors des {n} permanents ; attribué à {m}, qui l'affiche par défaut s'il est son premier workspace.",
                    ws = ws,
                    n = upto,
                    m = screen
                ))
                .font(self.font)
                .size(crate::ui::tokens::ts(12.0))
                .color(dim)
                .into()
            })
            .collect();
        column![
            self.section("Écrans"),
            text(
                "Le premier workspace d'un écran est celui qu'il affiche par défaut. Un workspace \
                 permanent change d'écran aussitôt ; les autres, à leur création."
            )
            .font(self.font)
            .size(crate::ui::tokens::ts(12.0))
            .color(dim),
            self.field(
                "Écran de chaque workspace",
                "workspace_monitors",
                column(rows).spacing(8)
            ),
            column(extras).spacing(4),
            self.adv(
                "Écrans dédiés : seulement leurs workspaces, les autres vont sur l'écran principal",
                || self.field(
                    "",
                    "workspace_dedicated",
                    column(self.monitors.iter().map(|m| {
                        let name = m.name.clone();
                        self.focusable(
                            self.toggle(g.workspace_dedicated.contains(&m.name))
                                .label(m.name.clone())
                                .on_toggle(move |v| wrap(Msg::Dedicated(name.clone(), v))),
                        )
                    }))
                    .spacing(8),
                )
            ),
        ]
        .spacing(14)
        .into()
    }

    /// Onglet « Sélecteur » : le style du sélecteur de workspaces de la barre.
    fn selector_page(&self) -> Element<'_, UiMsg> {
        use crate::config::WsSelector;
        let g = &self.cfg.general;
        let dim = self.ink().dim;
        let choice = |label: &'static str, v: WsSelector| {
            self.focusable(
                radio(crate::i18n::tr(label), v, Some(g.workspace_selector), |v| {
                    wrap(Msg::Selector(v))
                })
                .font(self.font),
            )
        };
        column![
            self.section("Style du sélecteur"),
            self.field(
                "Sélecteur de la barre",
                "workspace_selector",
                column![
                    choice("Touches en relief — une touche par espace, l'active enfoncée", WsSelector::Relief),
                    choice("Rail segmenté — un rail continu, pilule glissante sur l'actif", WsSelector::Rail),
                    choice("Miniatures — minimap des fenêtres de chaque espace", WsSelector::Miniatures),
                    choice(
                        "Icônes d'activité — l'icône d'une application ouverte dans chaque espace",
                        WsSelector::Icones
                    ),
                    choice("Numéros — une capsule numérotée par espace", WsSelector::Numeros),
                    choice("Points — un point par espace, l'actif allongé", WsSelector::Points),
                    text(crate::i18n::tr(
                        "La barre change aussitôt. Les miniatures et les icônes suivent les fenêtres de chaque espace."
                    ))
                    .font(self.font)
                    .size(crate::ui::tokens::ts(12.0))
                    .color(dim),
                    // Graphite réserve le centre au lanceur.
                    (self.cfg.bar.as_ref().is_some_and(|b| b.style == crate::config::BarStyle::Graphite))
                        .then(|| {
                            text(crate::i18n::tr(
                                "Graphite centre le lanceur ; les espaces de travail ajoutés à la barre restent à droite.",
                            ))
                            .font(self.font)
                            .size(crate::ui::tokens::ts(12.0))
                            .color(dim)
                        }),
                ]
                .spacing(8),
            ),
            self.section("Écran d'organisation"),
            text(crate::i18n::tr(
                "SUPER+Tab ouvre l'écran « Espaces de travail » : les fenêtres de chaque espace en \
                 minimap, à glisser d'un espace à l'autre. Double-clic sur un titre pour renommer \
                 l'espace, « + Nouvel espace » pour en créer un."
            ))
            .font(self.font)
            .size(crate::ui::tokens::ts(12.0))
            .color(dim),
        ]
        .spacing(14)
        .into()
    }

    pub(in crate::ui) fn tab_workspaces<'a>(&'a self, p: &'a Panel) -> Element<'a, UiMsg> {
        use crate::config::{AppMatch, MAX_WORKSPACES};
        let g = &self.cfg.general;
        let fg = color(g.theme.fg, 1.0);
        let dim = self.ink().dim;
        let small = |s: String| {
            text(s)
                .font(self.font)
                .size(crate::ui::tokens::ts(12.0))
                .color(dim)
        };

        // Nombre de workspaces : interrupteur, puis − N +.
        let count = self.settings.workspaces;
        let shown = g.workspaces.or(count).unwrap_or(5);
        let step = |n: u8| wrap(Msg::WsCount(Some(n)));
        let mut stepper = row![
            self.focusable(
                self.toggle(count.is_some())
                    .label(crate::i18n::tr("Nombre fixe"))
                    .on_toggle(move |on| wrap(Msg::WsCount(on.then_some(shown))))
            ),
        ]
        .spacing(14)
        .align_y(Alignment::Center);
        if count.is_some() {
            stepper = stepper.push(
                row![
                    self.focusable_when(
                        button(text("−").font(self.font).size(crate::ui::tokens::ts(15.0)))
                            .padding([2, 12])
                            .on_press_maybe((shown > 1).then(|| step(shown - 1))),
                        shown > 1
                    ),
                    text(shown.to_string())
                        .font(self.font)
                        .size(crate::ui::tokens::ts(15.0))
                        .width(32)
                        .align_x(Alignment::Center),
                    self.focusable_when(
                        button(text("+").font(self.font).size(crate::ui::tokens::ts(15.0)))
                            .padding([2, 12])
                            .on_press_maybe((shown < MAX_WORKSPACES).then(|| step(shown + 1))),
                        shown < MAX_WORKSPACES
                    ),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
            );
        }
        let count_help = match g.workspaces {
            Some(n) => crate::tr!(
                "Les workspaces 1 à {n} existent toujours, même vides, et restent dans la barre. \
                 Leur écran se règle ci-dessous.",
                n = n
            ),
            None => crate::i18n::tr(
                "Hyprland crée les workspaces à la demande et retire ceux qui sont vides.",
            )
            .into(),
        };

        // Workspaces proposés aux affectations.
        let upto = g.workspaces.unwrap_or(10).max(1);
        // Chaque écran compte les siens : l'affectation nomme l'écran.
        let univers = crate::univers::on(&self.cfg);
        let place = |ws: &str| {
            WsTarget(if univers {
                self.workspace_target(ws)
            } else {
                ws.into()
            })
        };
        let mut targets: Vec<WsTarget> = Vec::new();
        if univers {
            let all = crate::univers::resolve(g, self.primary_monitor().as_deref());
            for m in &self.monitors {
                let s = all.get(&m.name).or(all.get(crate::univers::ANY));
                let n = s.copied().unwrap_or_default().count();
                targets.extend((1..=n).map(|n| WsTarget(crate::univers::target(&m.name, n))));
            }
        } else {
            targets.extend((1..=upto).map(|i| WsTarget(i.to_string())));
        }
        for a in &self.cfg.assigns {
            let t = place(&a.workspace);
            if !targets.contains(&t) {
                targets.push(t);
            }
        }
        let target_w = if univers { 150 } else { 70 };
        let app_name = |app: &AppMatch| match app {
            AppMatch::App(id) => self
                .apps
                .iter()
                .find(|a| &a.id == id)
                .map(|a| a.name.clone())
                .unwrap_or_else(|| id.clone()),
            AppMatch::Class(re) => crate::tr!("classe {re}", re = re),
        };

        let mut rules = column![].spacing(8);
        if self.settings.assigns.is_empty() {
            rules = rules.push(small("Aucune affectation réglée ici.".into()));
        }
        for (i, a) in self.settings.assigns.iter().enumerate() {
            let overridden = self
                .cfg
                .assigns
                .iter()
                .any(|u| u.origin == Origin::User && u.app == a.app);
            let mut name = column![
                text(app_name(&a.app))
                    .font(self.font)
                    .size(crate::ui::tokens::ts(13.0))
            ];
            if overridden {
                name = name.push(
                    crate::ui::selectable::selectable(
                        "surchargée dans hyprdesk.lua — sans effet ici",
                    )
                    .font(self.font)
                    .size(crate::ui::tokens::ts(12.0))
                    .color(crate::ui::tone::warning()),
                );
            }
            rules = rules.push(
                row![
                    name.width(Length::Fill),
                    small("workspace".into()),
                    self.choosable(
                        pick_list(targets.clone(), Some(place(&a.workspace)), move |w| {
                            wrap(Msg::AssignWorkspace(i, w.0))
                        })
                        .font(self.font)
                        .width(target_w)
                    ),
                    self.focusable(
                        self.toggle(a.silent)
                            .label(crate::i18n::tr("Sans y aller"))
                            .on_toggle(move |v| wrap(Msg::AssignRuleSilent(i, v)))
                    ),
                    self.focusable(
                        button(
                            text("Retirer")
                                .font(self.font)
                                .size(crate::ui::tokens::ts(13.0))
                        )
                        .padding([4, 10])
                        .on_press(wrap(Msg::RemoveAssign(i)))
                    ),
                ]
                .spacing(12)
                .align_y(Alignment::Center),
            );
        }
        let user_rules: Vec<String> = self
            .cfg
            .assigns
            .iter()
            .filter(|a| a.origin == Origin::User)
            .map(|a| format!("{} → {}", app_name(&a.app), a.workspace))
            .collect();
        if !user_rules.is_empty() {
            rules = rules.push(small(crate::tr!(
                "Dans hyprdesk.lua : {rules}",
                rules = user_rules.join(" · ")
            )));
        }

        // Ajout : recherche parmi les applications installées, ou classe brute.
        let filter = p.workspaces.assign_filter.trim().to_lowercase();
        let mut picker = column![].spacing(2);
        if !filter.is_empty() {
            let pick = |label: String, detail: String, m: AppMatch| {
                self.focusable(
                    button(
                        row![
                            text(label)
                                .font(self.font)
                                .size(crate::ui::tokens::ts(13.0))
                                .width(Length::Fill),
                            text(detail)
                                .font(self.font)
                                .size(crate::ui::tokens::ts(12.0))
                                .color(dim)
                        ]
                        .spacing(8),
                    )
                    .width(Length::Fill)
                    .padding([6, 10])
                    .on_press(wrap(Msg::AddAssign(m)))
                    .style(move |_, s| button::Style {
                        background: matches!(s, button::Status::Hovered)
                            .then(|| Background::Color(Color { a: 0.1, ..fg })),
                        text_color: fg,
                        border: Border::default().rounded(6),
                        ..Default::default()
                    }),
                )
            };
            for a in self
                .apps
                .iter()
                // Nom, identifiant, puis nom générique, mots-clés, programme (MLG-443).
                .filter(|a| a.matches_filter(&filter))
                .take(10)
            {
                picker = picker.push(pick(
                    a.name.clone(),
                    a.id.clone(),
                    AppMatch::App(a.id.clone()),
                ));
            }
            let raw = p.workspaces.assign_filter.trim().to_string();
            picker = picker.push(pick(
                crate::tr!("Classe de fenêtre « {raw} »", raw = raw),
                crate::i18n::tr("expression régulière").into(),
                AppMatch::Class(raw),
            ));
        }

        // hyprland.lua pose aussi des règles de workspace : elles se
        // contredisent avec celles-ci (écran d'un autre poste, workspace
        // caché…) ; le ménage les commente, LYRA explique.
        let warn = if p.workspaces.foreign_rules.is_empty() {
            Element::from(iced::widget::Space::new())
        } else {
            let lines: Vec<String> = p
                .workspaces
                .foreign_rules
                .iter()
                .map(|(n, l)| format!("{n} · {l}"))
                .collect();
            let prompt = crate::tr!(
                "Dans ma session Hyprland, hyprdesk place les workspaces (Réglages → Workspaces), mais hyprland.lua pose aussi ses propres règles de workspace :\n{l}\nCertains workspaces ne s'affichent pas. Explique-moi le conflit (écrans absents, règles en double) et propose la correction, en laissant hyprdesk placer les workspaces. Demande-moi avant de modifier quoi que ce soit, et ne touche jamais à inputs.lua ni à monitors.lua.",
                l = lines.join("\n")
            );
            iced::widget::container(
                column![
                    text(crate::tr!(
                        "hyprland.lua pose aussi {n} règle(s) de workspace : elles peuvent cacher des workspaces ou contredire celles-ci.",
                        n = lines.len()
                    ))
                    .font(self.font)
                    .size(crate::ui::tokens::ts(13.0))
                    .color(crate::ui::tone::warning()),
                    small(lines.join("\n")),
                    row![
                        self.focusable(iced::widget::button(text("Ouvrir le ménage de hyprland.lua").font(self.font).size(crate::ui::tokens::ts(12.0)))
                            .padding([4, 10])
                            .on_press(UiMsg::Control(crate::control::Command::Settings("hyprconfig".into())))),
                        self.lyra_button(crate::i18n::tr("Workspaces"), prompt),
                    ]
                    .spacing(10)
                    .align_y(iced::Alignment::Center),
                ]
                .spacing(8),
            )
            .padding(12)
            .style(move |_| iced::widget::container::Style {
                border: iced::Border::default()
                    .rounded(10)
                    .width(1)
                    .color(iced::Color { a: 0.6, ..crate::ui::tone::warning() }),
                ..Default::default()
            })
            .into()
        };
        if self.on_subtab(INFO.id, "ecrans") && crate::univers::on(&self.cfg) {
            return column![warn, self.screen_spaces()].spacing(14).into();
        }
        if self.on_subtab(INFO.id, "ecrans") {
            return column![
                warn,
                self.section("Nombre de workspaces"),
                self.field("Workspaces permanents", "workspaces", stepper),
                small(count_help),
                self.workspace_screens(),
            ]
            .spacing(14)
            .into();
        }
        if self.on_subtab(INFO.id, "selecteur") {
            return self.selector_page();
        }
        column![
            self.section("Applications"),
            small(
                "Les fenêtres d'une application s'ouvrent sur le workspace choisi. \
                 « Sans y aller » : elles s'y ouvrent sans vous y emmener."
                    .into()
            ),
            rules,
            self.field(
                "Affecter une application",
                "",
                column![
                    row![
                        text_input(
                            crate::i18n::tr("Rechercher (firefox, code…)"),
                            &p.workspaces.assign_filter
                        )
                        .font(self.font)
                        .on_input(|s| wrap(Msg::AssignFilter(s)))
                        .padding(8)
                        .width(Length::Fill),
                        small("vers".into()),
                        self.choosable(
                            pick_list(
                                targets.clone(),
                                Some(place(&p.workspaces.assign_target)),
                                |w| { wrap(Msg::AssignTarget(w.0)) }
                            )
                            .font(self.font)
                            .width(target_w)
                        ),
                    ]
                    .spacing(10)
                    .align_y(Alignment::Center),
                    self.focusable(
                        self.toggle(p.workspaces.assign_silent)
                            .label(crate::i18n::tr("Sans y aller"))
                            .on_toggle(|v| wrap(Msg::AssignSilent(v)))
                    ),
                    picker,
                ]
                .spacing(8),
            ),
        ]
        .spacing(14)
        .into()
    }

    pub(in crate::ui) fn workspaces_update(&mut self, msg: Msg) -> Task<UiMsg> {
        let Some(panel) = self.panel.as_mut() else {
            return Task::none();
        };
        match msg {
            Msg::Foreign(l) => {
                panel.workspaces.foreign_rules = l;
                Task::none()
            }
            Msg::WsCount(n) => {
                self.settings.workspaces = n;
                self.commit()
            }
            Msg::AssignFilter(f) => {
                panel.workspaces.assign_filter = f;
                Task::none()
            }
            Msg::AssignTarget(w) => {
                panel.workspaces.assign_target = w;
                Task::none()
            }
            Msg::AssignSilent(v) => {
                panel.workspaces.assign_silent = v;
                Task::none()
            }
            Msg::AddAssign(app) => {
                let (ws, silent) = (
                    panel.workspaces.assign_target.clone(),
                    panel.workspaces.assign_silent,
                );
                panel.workspaces.assign_filter.clear();
                self.settings.set_assign(app, &ws, silent);
                self.commit()
            }
            Msg::AssignWorkspace(i, ws) => {
                if let Some(a) = self.settings.assigns.get_mut(i) {
                    a.workspace = ws;
                }
                self.commit()
            }
            Msg::AssignRuleSilent(i, v) => {
                if let Some(a) = self.settings.assigns.get_mut(i) {
                    a.silent = v;
                }
                self.commit()
            }
            Msg::RemoveAssign(i) => {
                self.settings.remove_assign(i);
                self.commit()
            }
            Msg::Dedicated(mon, on) => {
                let mut set = self
                    .settings
                    .workspace_dedicated
                    .clone()
                    .unwrap_or_else(|| self.cfg.general.workspace_dedicated.clone());
                if on {
                    set.insert(mon);
                } else {
                    set.remove(&mon);
                }
                self.settings.workspace_dedicated = Some(set);
                self.commit()
            }
            Msg::Selector(v) => {
                self.settings.workspace_selector = Some(v);
                self.commit()
            }
            Msg::WsMonitor(ws, mon) => {
                let mut map = self
                    .settings
                    .workspace_monitors
                    .clone()
                    .unwrap_or_else(|| self.cfg.general.workspace_monitors_declared.clone());
                for l in map.values_mut() {
                    l.retain(|w| *w != ws);
                }
                if let Some(mon) = mon {
                    let l = map.entry(mon).or_default();
                    l.push(ws);
                    l.sort_by_key(|w| w.parse::<i64>().unwrap_or(i64::MAX));
                }
                map.retain(|_, l| !l.is_empty());
                self.settings.workspace_monitors = Some(map);
                self.commit()
            }
        }
    }
}
