//! Paquet intégré « Layouts » : disposition des fenêtres par Hyprland —
//! layout par défaut et par workspace, options de Dwindle, Master et
//! Scrolling, layouts personnalisés fournis par hyprdesk.
//! Domaine : `crate::tiling`.
//!
//! Contrat d'un paquet de réglages : voir `docs/PLUGINS.md`.

use std::collections::BTreeMap;

use crate::i18n::text;
use iced::widget::{button, column, container, pick_list, row};
use iced::{Alignment, Border, Color, Element, Length, Task};

use super::super::panel::PanelMsg;
use super::super::{App, Msg as UiMsg, color};
use super::{PluginInfo, PluginMsg};
use crate::config::Config;
use crate::tiling::{self, Tiling};

pub const INFO: PluginInfo = PluginInfo {
    id: "layouts",
    label: "Layouts",
    icon: "view-grid",
    summary: "Disposition des fenêtres : layout par défaut et par workspace, options de \
              Dwindle, Master et Scrolling, layouts personnalisés.",
    builtin: true,
};

/// Onglets du paquet.
pub const TABS: &[super::SubTab] = &[
    ("general", "Général"),
    ("dwindle", "Dwindle"),
    ("master", "Master"),
    ("scrolling", "Scrolling"),
    ("monocle", "Monocle"),
    ("custom", "Personnalisés"),
];

pub fn wrap(m: Msg) -> UiMsg {
    UiMsg::Panel(PanelMsg::Plugin(PluginMsg::Layouts(m)))
}

#[derive(Debug, Clone, Default)]
pub struct State {
    /// Valeurs en place dans Hyprland (`dwindle.preserve_split` → `true`).
    pub current: BTreeMap<String, String>,
    /// Raccourcis lus dans hyprland.lua.
    pub binds: Vec<tiling::Bind>,
}

#[derive(Debug, Clone)]
pub enum Msg {
    /// Layout par défaut (`None` : celui de hyprland.lua).
    Default(Option<String>),
    /// Layout d'un workspace (`None` : le layout par défaut).
    Workspace(String, Option<String>),
    /// Workspaces d'un écran : ce qui est dit change, le reste demeure.
    Space(String, crate::univers::Space),
    Current(BTreeMap<String, String>),
    Binds(Vec<tiling::Bind>),
    /// Copie une ligne Lua (presse-papiers).
    Copy(String),
}

/// Réglages effectifs : ceux de la config, ou rien si le paquet est coupé.
pub fn effective(cfg: &Config) -> Tiling {
    if cfg.plugin_on(INFO.id) {
        cfg.general.tiling.clone()
    } else if crate::compositeur::actuel().retient_le_rangement() {
        // La barre propose les rangements même sans le paquet.
        cfg.general.tiling.screens_only()
    } else {
        Tiling::default()
    }
}

/// Lit les valeurs en place dans Hyprland, hors du fil de l'interface.
pub fn load_current() -> Task<UiMsg> {
    Task::perform(
        async {
            tokio::task::spawn_blocking(tiling::current)
                .await
                .unwrap_or_default()
        },
        |m| wrap(Msg::Current(m)),
    )
}

/// Lit les raccourcis de hyprland.lua.
pub fn load_binds(config_path: std::path::PathBuf) -> Task<UiMsg> {
    Task::perform(
        async move {
            tokio::task::spawn_blocking(move || tiling::load_binds(&config_path))
                .await
                .unwrap_or_default()
        },
        |b| wrap(Msg::Binds(b)),
    )
}

/// Choix d'un layout dans une liste (avec « par défaut »).
#[derive(Debug, Clone, PartialEq)]
struct LayoutChoice {
    value: Option<String>,
    label: String,
}

impl std::fmt::Display for LayoutChoice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.label)
    }
}

/// Choix d'un univers dans une liste.
#[derive(Debug, Clone, Copy, PartialEq)]
struct ShapeChoice(crate::univers::Shape);

impl std::fmt::Display for ShapeChoice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(crate::i18n::tr(self.0.label()))
    }
}

impl App {
    fn tiling_settings(&self) -> Tiling {
        self.settings
            .tiling
            .clone()
            .unwrap_or_else(|| self.cfg.general.tiling.clone())
    }

    pub(in crate::ui) fn edit_tiling(&mut self, f: impl FnOnce(&mut Tiling)) {
        let mut t = self.tiling_settings();
        f(&mut t);
        self.settings.tiling = Some(t);
    }

    /// Pose les layouts dans Hyprland (hors du fil de l'interface).
    pub(in crate::ui) fn sync_tiling(&self) -> Task<UiMsg> {
        let mut t = effective(&self.cfg);
        t.screens = if crate::univers::on(&self.cfg) {
            crate::univers::resolve(&self.cfg.general, self.primary_monitor().as_deref())
        } else {
            BTreeMap::new()
        };
        Task::perform(
            async move {
                let set = move || {
                    if !t.screens.is_empty() && crate::univers::served() {
                        t.one_per_screen();
                    } else {
                        t.screens.clear();
                    }
                    tiling::apply(&t)
                };
                let r = tokio::task::spawn_blocking(set).await;
                if let Ok(Err(e)) = r {
                    tracing::warn!("{}", crate::tr!("layouts : {e}", e = e));
                }
            },
            |_| UiMsg::Noop,
        )
    }

    pub(in crate::ui) fn layouts_page(&self) -> Element<'_, UiMsg> {
        let tab = self.subtab(INFO.id);
        match tab {
            "custom" => self.layouts_custom(),
            // Les raccourcis d'abord : c'est ce qu'on cherche en ouvrant l'onglet.
            "dwindle" | "master" | "scrolling" => column![
                self.layout_keys(tab),
                self.adv("Réglages de la disposition", || self.layouts_options(tab))
            ]
            .spacing(14)
            .into(),
            "monocle" => column![
                self.section("Monocle"),
                text(crate::i18n::tr(
                    "Une seule fenêtre visible à la fois, en plein écran ; les autres attendent \
                     derrière. Pas d'option : on passe de l'une à l'autre par raccourci."
                ))
                .font(self.font)
                .size(crate::ui::tokens::ts(12.0))
                .color(Color {
                    a: 0.6,
                    ..color(self.cfg.general.theme.fg, 1.0)
                }),
                self.layout_keys("monocle"),
            ]
            .spacing(14)
            .into(),
            _ => self.layouts_general(),
        }
    }

    fn layout_choices(&self, none_label: &str) -> Vec<LayoutChoice> {
        let mut v = vec![LayoutChoice {
            value: None,
            label: none_label.to_string(),
        }];
        v.extend(tiling::BUILTIN.iter().map(|(n, l)| LayoutChoice {
            value: Some(n.to_string()),
            label: l.to_string(),
        }));
        v.extend(tiling::CUSTOM.iter().map(|c| LayoutChoice {
            value: Some(c.name.to_string()),
            label: crate::tr!("{label} (hyprdesk)", label = crate::i18n::tr(c.label)),
        }));
        // Un layout Lua réglé à la main reste proposé.
        let t = self.cfg.general.tiling.clone();
        for name in t.layout.iter().chain(t.workspaces.values()) {
            if !v.iter().any(|c| c.value.as_deref() == Some(name.as_str())) {
                v.push(LayoutChoice {
                    value: Some(name.clone()),
                    label: name.clone(),
                });
            }
        }
        v
    }

    fn layouts_general(&self) -> Element<'_, UiMsg> {
        let g = &self.cfg.general;
        let dim = self.ink().dim;
        let small = |s: String| {
            text(s)
                .font(self.font)
                .size(crate::ui::tokens::ts(12.0))
                .color(dim)
        };
        let t = &g.tiling;
        let current = self
            .panel
            .as_ref()
            .and_then(|p| p.layouts.current.get("general.layout").cloned());
        let from_hypr = crate::tr!(
            "Celui de hyprland.lua ({layout})",
            layout = current.clone().unwrap_or_else(|| "dwindle".into())
        );
        let choices = self.layout_choices(&from_hypr);
        let selected = choices.iter().find(|c| c.value == t.layout).cloned();
        let default_pick = self.choosable(
            pick_list(choices.clone(), selected, |c: LayoutChoice| {
                wrap(Msg::Default(c.value))
            })
            .font(self.font)
            .width(320),
        );

        // Un layout par workspace : ceux qui existent toujours, et ceux déjà réglés.
        let upto = g.workspaces.unwrap_or(10).max(1) as usize;
        let mut names: Vec<String> = (1..=upto).map(|i| i.to_string()).collect();
        for w in t.workspaces.keys() {
            if !names.contains(w) {
                names.push(w.clone());
            }
        }
        let ws_choices = self.layout_choices(crate::i18n::tr("Par défaut"));
        // Deux par ligne quand elles tiennent, sinon une : la liste passait
        // sous la suivante et sa flèche sur le texte. La case du libellé suit
        // le texte agrandi (HIG TYP-08).
        let label_w = 110.0 * crate::ui::tokens::text_growth();
        let per_row = if self.detail_width() >= 2.0 * (label_w + 8.0 + 180.0) + 16.0 {
            2
        } else {
            1
        };
        // Les écrans d'abord : ce que règle aussi le menu de la barre.
        names.retain(|w| !w.starts_with("m["));
        let mut screens: Vec<String> = self.monitors.iter().map(|m| m.name.clone()).collect();
        screens.sort();
        let key = |m: &String| (tiling::screen_key(m), m.clone());
        let screens: Vec<(String, String)> = screens.iter().map(key).collect();
        let names: Vec<(String, String)> = names
            .into_iter()
            .map(|w| {
                let label = crate::tr!("Workspace {ws}", ws = w);
                (w, label)
            })
            .collect();
        let line = |pair: &[(String, String)]| {
            row(pair.iter().map(|(ws, label)| {
                let now = t.workspaces.get(ws).cloned();
                let sel = ws_choices.iter().find(|c| c.value == now).cloned();
                let w = ws.clone();
                row![
                    text(label.clone())
                        .font(self.font)
                        .size(crate::ui::tokens::ts(13.0))
                        .width(label_w)
                        .wrapping(iced::widget::text::Wrapping::WordOrGlyph),
                    self.choosable(
                        pick_list(ws_choices.clone(), sel, move |c: LayoutChoice| {
                            wrap(Msg::Workspace(w.clone(), c.value))
                        })
                        .font(self.font)
                        .width(180)
                    ),
                ]
                .spacing(8)
                .align_y(Alignment::Center)
                .width(Length::Fill)
                .into()
            }))
            .spacing(16)
            .into()
        };
        let rows: Vec<Element<'_, UiMsg>> = names.chunks(per_row).map(line).collect();
        // Chaque écran compte ses workspaces : un rangement par écran.
        let univers = crate::univers::on(&self.cfg);
        let screen_rows: Vec<Element<'_, UiMsg>> = screens.chunks(per_row).map(line).collect();
        column![
            self.section("Layout par défaut"),
            self.field("Layout des workspaces", "layout", default_pick),
            small(
                crate::i18n::tr(
                    "Dwindle découpe en deux à chaque fenêtre ; Master garde une fenêtre principale \
                     et une pile ; Scrolling aligne des colonnes qui défilent ; Monocle montre une \
                     fenêtre à la fois, en plein écran."
                )
                .into()
            ),
            self.section("Par écran"),
            self.field(
                "Layout de chaque écran",
                "layout_workspaces",
                column(screen_rows).spacing(8)
            ),
            univers.then(|| self.screen_spaces()),
            (!univers).then(|| self.section("Par workspace")),
            (!univers).then(|| self.field(
                "Layout de chaque workspace",
                "layout_workspaces",
                column(rows).spacing(8)
            )),
            small(
                crate::i18n::tr(
                    "S'applique tout de suite, y compris aux workspaces déjà ouverts. Les réglages \
                     faits ici l'emportent sur hyprland.lua ; revenir à « Celui de hyprland.lua » \
                     lui rend la main."
                )
                .into()
            ),
        ]
        .spacing(14)
        .into()
    }

    /// Les workspaces de chaque écran : combien, et dans quel univers. Le même
    /// choix que dans le menu de la barre ; aussi sur la page Workspaces.
    pub(in crate::ui) fn screen_spaces(&self) -> Element<'_, UiMsg> {
        use crate::univers::{ANY, MAX, Shape, Space};
        let all = crate::univers::resolve(&self.cfg.general, self.primary_monitor().as_deref());
        let mut screens: Vec<String> = self.monitors.iter().map(|m| m.name.clone()).collect();
        screens.sort();
        let label_w = 110.0 * crate::ui::tokens::text_growth();
        let shapes: Vec<ShapeChoice> = Shape::ALL.into_iter().map(ShapeChoice).collect();
        let counts: Vec<u32> = (1..=MAX).collect();
        let rows = screens.into_iter().map(|screen| {
            let now = all
                .get(&screen)
                .or(all.get(ANY))
                .copied()
                .unwrap_or_default();
            let (a, b) = (screen.clone(), screen.clone());
            row![
                text(screen)
                    .font(self.font)
                    .size(crate::ui::tokens::ts(13.0))
                    .width(label_w),
                self.choosable(
                    pick_list(
                        shapes.clone(),
                        Some(ShapeChoice(now.shape())),
                        move |c: ShapeChoice| {
                            let shape = Some(c.0);
                            wrap(Msg::Space(a.clone(), Space { shape, count: None }))
                        }
                    )
                    .font(self.font)
                    .width(180)
                ),
                self.choosable(
                    pick_list(counts.clone(), Some(now.count()), move |n| {
                        let count = Some(n);
                        wrap(Msg::Space(b.clone(), Space { shape: None, count }))
                    })
                    .font(self.font)
                    .width(80)
                ),
                text(crate::i18n::tr("workspaces"))
                    .font(self.font)
                    .size(crate::ui::tokens::ts(13.0)),
            ]
            .spacing(8)
            .align_y(Alignment::Center)
            .into()
        });
        column![
            self.section("Univers"),
            self.field(
                "Workspaces de chaque écran",
                "screen_workspaces",
                column(rows).spacing(8)
            ),
            text(crate::i18n::tr(
                "Chaque écran compte ses workspaces à partir de 1. Aligné : côte à côte. Grille : \
                 en lignes et en colonnes. Plan infini : un seul plan où toutes les fenêtres \
                 flottent, sans layout, et où les numéros sont des lieux. Globe : on en fait le \
                 tour, et de loin on le voit rond. S'il y en a moins, les fenêtres de ceux qui \
                 partent rejoignent le dernier."
            ))
            .font(self.font)
            .size(crate::ui::tokens::ts(12.0))
            .color(self.ink().dim),
        ]
        .spacing(14)
        .into()
    }

    fn layouts_options(&self, section: &'static str) -> Element<'_, UiMsg> {
        let dim = self.ink().dim;
        let mut col = column![
            self.section(match section {
                "dwindle" => "Dwindle",
                "master" => "Master",
                _ => "Scrolling",
            }),
            text(match section {
                "dwindle" => crate::i18n::tr(
                    "Chaque nouvelle fenêtre partage en deux la place de la fenêtre active, \
                     en alternant le sens."
                ),
                "master" => crate::i18n::tr(
                    "Une fenêtre maître occupe une grande part de l'écran ; les autres \
                     s'empilent à côté."
                ),
                _ => crate::i18n::tr(
                    "Les fenêtres sont rangées en colonnes qui défilent, au-delà de l'écran \
                     si besoin."
                ),
            })
            .font(self.font)
            .size(crate::ui::tokens::ts(12.0))
            .color(dim),
        ]
        .spacing(14);
        for o in tiling::OPTIONS.iter().filter(|o| o.section == section) {
            col = col.push(self.opt_field(crate::ui::hyprset::Store::Tiling, &o.path()));
        }
        col.into()
    }

    fn layouts_custom(&self) -> Element<'_, UiMsg> {
        let g = &self.cfg.general;
        let fg = color(g.theme.fg, 1.0);
        let dim = self.ink().dim;
        let accent = color(g.theme.accent, 1.0);
        let mut col = column![
            self.section("Layouts de hyprdesk"),
            text(crate::i18n::tr(
                "Écrits en Lua avec l'API de layouts de Hyprland, enregistrés par hyprdesk. \
                 À choisir comme layout par défaut ou pour un workspace (onglet Général)."
            ))
            .font(self.font)
            .size(crate::ui::tokens::ts(12.0))
            .color(dim),
        ]
        .spacing(14);
        for c in tiling::CUSTOM {
            let active = g.tiling.layout.as_deref() == Some(c.name);
            col = col.push(
                container(
                    row![
                        column![
                            text(crate::i18n::tr(c.label))
                                .font(self.font)
                                .size(crate::ui::tokens::ts(13.0)),
                            text(crate::i18n::tr(c.summary))
                                .font(self.font)
                                .size(crate::ui::tokens::ts(12.0))
                                .color(dim),
                        ]
                        .spacing(4)
                        .width(Length::Fill),
                        if active {
                            Element::from(
                                text(crate::i18n::tr("par défaut"))
                                    .font(self.font)
                                    .size(crate::ui::tokens::ts(12.0))
                                    .color(accent),
                            )
                        } else {
                            self.focusable(
                                button(
                                    text(crate::i18n::tr("Par défaut"))
                                        .font(self.font)
                                        .size(crate::ui::tokens::ts(12.0)),
                                )
                                .padding([4, 10])
                                .style(button::secondary)
                                .on_press(wrap(Msg::Default(Some(c.name.to_string())))),
                            )
                        },
                    ]
                    .spacing(12)
                    .align_y(Alignment::Center),
                )
                .padding(10)
                .style(move |_| container::Style {
                    border: Border::default()
                        .rounded(10)
                        .width(1)
                        .color(Color { a: 0.15, ..fg }),
                    ..Default::default()
                }),
            );
        }
        col = col.push(self.section("Le vôtre"));
        col = col.push(
            text(crate::i18n::tr(
                "Dans hyprland.lua : hl.layout.register(\"mien\", { recalculate = function(ctx) \
                 for i, t in ipairs(ctx.targets) do t:place(ctx:column(i, #ctx.targets)) end \
                 end }) — puis, ici ou dans hyprdesk.lua : layout = \"lua:mien\". Outils de ctx : \
                 area, targets, grid_cell(i, colonnes, rangées), column(i, n), row(i, n), \
                 split(boîte, côté, part).",
            ))
            .font(self.font)
            .size(crate::ui::tokens::ts(12.0))
            .color(dim),
        );
        col.into()
    }

    /// Raccourcis d'un layout : ceux de hyprland.lua, puis ceux proposés.
    fn layout_keys(&self, layout: &str) -> Element<'_, UiMsg> {
        let g = &self.cfg.general;
        let fg = color(g.theme.fg, 1.0);
        let dim = self.ink().dim;
        let accent = color(g.theme.accent, 1.0);
        let warn = crate::ui::tone::warning();
        let binds = self
            .panel
            .as_ref()
            .map(|p| p.layouts.binds.as_slice())
            .unwrap_or_default();
        let lines = tiling::key_lines(layout, binds);
        let chip = |s: String, c: Color| {
            container(
                text(s)
                    .font(self.font)
                    .size(crate::ui::tokens::ts(12.0))
                    .color(c),
            )
            .padding([2, 8])
            .style(move |_| container::Style {
                background: Some(Color { a: 0.08, ..fg }.into()),
                border: Border::default()
                    .rounded(6)
                    .width(1)
                    .color(Color { a: 0.2, ..c }),
                ..Default::default()
            })
        };
        let mut col = column![
            self.section("Raccourcis"),
            text(match layout {
                "scrolling" => crate::i18n::tr(
                    "Changer de fenêtre à gauche ou à droite passe d'une colonne à l'autre ; \
                     déplacer la fenêtre à gauche ou à droite la change de colonne."
                ),
                _ => crate::i18n::tr(
                    "Lus dans hyprland.lua. Une action sans raccourci : celui proposé, à ajouter \
                     à hyprland.lua (bouton Copier)."
                ),
            })
            .font(self.font)
            .size(crate::ui::tokens::ts(12.0))
            .color(dim),
        ]
        .spacing(8);
        if binds.is_empty() {
            col = col.push(
                text(crate::i18n::tr(
                    "Aucun raccourci lu (hyprland.lua introuvable à côté de hyprdesk.lua).",
                ))
                .font(self.font)
                .size(crate::ui::tokens::ts(12.0))
                .color(dim),
            );
        }
        for l in lines {
            let mut keys = row![].spacing(6).align_y(Alignment::Center);
            for b in &l.bound {
                keys = keys.push(chip(b.clone(), accent));
            }
            if let Some((s, free)) = l.suggest {
                keys = keys.push(chip(s.to_string(), dim));
                keys = keys.push(
                    text(if free {
                        crate::i18n::tr("proposé")
                    } else {
                        crate::i18n::tr("proposé, déjà pris")
                    })
                    .font(self.font)
                    .size(crate::ui::tokens::ts(12.0))
                    .color(if free { dim } else { warn }),
                );
                if let Some(lua) = l.lua.clone() {
                    keys = keys.push(
                        self.focusable(
                            button(
                                text(crate::i18n::tr("Copier"))
                                    .font(self.font)
                                    .size(crate::ui::tokens::ts(12.0)),
                            )
                            .padding([2, 8])
                            .style(button::text)
                            .on_press(wrap(Msg::Copy(lua))),
                        ),
                    );
                }
            }
            col = col.push(
                row![
                    text(crate::i18n::tr(l.label))
                        .font(self.font)
                        .size(crate::ui::tokens::ts(13.0))
                        .width(Length::FillPortion(5)),
                    container(keys).width(Length::FillPortion(6)),
                ]
                .spacing(10)
                .align_y(Alignment::Center),
            );
        }
        col.into()
    }

    pub(in crate::ui) fn layouts_update(&mut self, msg: Msg) -> Task<UiMsg> {
        match msg {
            Msg::Binds(b) => {
                if let Some(p) = self.panel.as_mut() {
                    p.layouts.binds = b;
                }
                Task::none()
            }
            Msg::Copy(lua) => Task::perform(
                async move {
                    let _ = tokio::task::spawn_blocking(move || {
                        use std::io::Write;
                        if let Ok(mut c) = std::process::Command::new("wl-copy")
                            .stdin(std::process::Stdio::piped())
                            .spawn()
                        {
                            if let Some(i) = c.stdin.as_mut() {
                                let _ = i.write_all(lua.as_bytes());
                            }
                            drop(c.stdin.take());
                            let _ = c.wait();
                        }
                        crate::hypr::notify(
                            1,
                            2500,
                            crate::i18n::tr("hyprdesk : ligne copiée — à coller dans hyprland.lua"),
                        );
                    })
                    .await;
                },
                |_| UiMsg::Noop,
            ),
            Msg::Default(l) => {
                self.edit_tiling(|t| t.layout = l);
                self.commit()
            }
            Msg::Workspace(ws, l) => {
                self.edit_tiling(|t| match l {
                    Some(l) => {
                        t.workspaces.insert(ws, l);
                    }
                    None => {
                        t.workspaces.remove(&ws);
                    }
                });
                self.commit()
            }
            Msg::Space(screen, space) => {
                self.edit_tiling(|t| {
                    let own = t.screens.entry(screen).or_default();
                    own.shape = space.shape.or(own.shape);
                    own.count = space.count.or(own.count);
                });
                self.commit()
            }
            Msg::Current(m) => {
                if let Some(p) = self.panel.as_mut() {
                    p.layouts.current = m;
                }
                Task::none()
            }
        }
    }
}
