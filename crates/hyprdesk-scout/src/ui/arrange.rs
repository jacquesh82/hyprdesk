//! Mode Disposition : blocs glissés et emplacements (MLG-563).

use super::*;
use iced::widget::column;

impl<'a> Ui<'a> {
    /// Les blocs d'un bord, dans l'ordre de la disposition. En mode
    /// Disposition, pendant un glissé, un emplacement de dépôt s'intercale
    /// entre eux s'il peut recevoir ce qui est glissé (MLG-563).
    pub(super) fn edge(self, browser: &'a Browser, edge: Edge) -> Vec<El<'a>> {
        let blocks = self.app.settings.layout.edge(edge);
        let grab = self
            .grabbed(browser)
            .filter(|grab| grab.piece.accepts(Spot::Edge(edge, 0)));
        let mut items = Vec::new();
        for (index, block) in blocks.iter().enumerate() {
            if let Some(grab) = grab {
                items.push(self.spot(grab, Spot::Edge(edge, index), edge.horizontal()));
            }
            if let Some(element) = self.block(browser, *block) {
                items.push(element);
            }
        }
        if let Some(grab) = grab {
            items.push(self.spot(grab, Spot::Edge(edge, blocks.len()), edge.horizontal()));
        }
        items
    }

    /// Un bloc de la fenêtre ; rien s'il est masqué (hors mode Disposition,
    /// qui les montre tous pour qu'on puisse les placer).
    pub(super) fn block(self, browser: &'a Browser, block: Block) -> Option<El<'a>> {
        let settings = &self.app.settings;
        let arranging = browser.arrange.is_some();
        let (element, shown) = match block {
            Block::Toolbar => (self.toolbar(browser), true),
            Block::Footer => (self.footer(browser), true),
            // La barre latérale se recompose elle-même en mode Disposition :
            // ses sections se glissent aussi.
            Block::Sidebar => {
                let shown = settings.sidebar && browser.size.width >= 700.;
                if !shown && !arranging {
                    return None;
                }
                return Some(self.sidebar(browser));
            }
            Block::Inspector => {
                let shown = settings.inspector && browser.size.width >= 950.;
                if !shown && !arranging {
                    return None;
                }
                let element = self
                    .panel(
                        self.inspector(browser.tab(), false),
                        self.design.surface,
                        11.,
                    )
                    .width(settings.inspector_width)
                    .height(Fill)
                    .padding(13)
                    .into();
                (element, shown)
            }
        };
        if !arranging {
            return Some(element);
        }
        Some(self.veil(browser, element, block, shown))
    }

    /// Voile d'un bloc en mode Disposition : son nom, et une prise pour le
    /// glisser. Il couvre le bloc, dont les commandes ne répondent plus.
    pub(super) fn veil(
        self,
        browser: &'a Browser,
        element: El<'a>,
        block: Block,
        shown: bool,
    ) -> El<'a> {
        let d = self.design;
        let held = self
            .grabbed(browser)
            .is_some_and(|grab| grab.piece == Piece::Block(block));
        let label = self.arrange_label(block.glyph(), block.label(), !shown);
        let veil = container(label)
            .center_x(Fill)
            .center_y(Fill)
            .style(move |_| container::Style {
                background: fill(Color {
                    a: if held { 0.32 } else { 0.14 },
                    ..d.accent
                }),
                border: Border {
                    color: d.accent,
                    width: if held { 2. } else { 1. },
                    radius: 11.0.into(),
                },
                ..Default::default()
            });
        let veil = mouse_area(veil)
            .on_press(self.act(Action::Shell(ShellAction::ArrangeGrab(Piece::Block(block)))))
            .interaction(iced::mouse::Interaction::Grab);
        stack![element, opaque(veil)].into()
    }

    /// Nom d'un bloc ou d'une section en mode Disposition.
    pub(super) fn arrange_label(
        self,
        icon: &'static str,
        title: &'static str,
        hidden: bool,
    ) -> El<'a> {
        let mut label = row![
            glyph("grip", 14., self.design.muted),
            glyph(icon, 15., self.design.accent),
            self.body(self.tr_label(title))
                .font(self.design.typography.title)
                .wrapping(text::Wrapping::None),
        ]
        .spacing(7)
        .align_y(Alignment::Center);
        if hidden {
            label = label.push(self.caption(self.tr_label("hidden")));
        }
        self.panel(label, self.design.raised, 8.)
            .padding([5, 10])
            .into()
    }

    /// Les fichiers, au centre, ne se déplacent pas.
    pub(super) fn arrange_center(self, files: El<'a>) -> El<'a> {
        let d = self.design;
        let label = self
            .panel(
                row![
                    glyph("folder", 15., d.muted),
                    self.body(self.tr_label("Files")).color(d.muted),
                ]
                .spacing(7)
                .align_y(Alignment::Center),
                d.raised,
                8.,
            )
            .padding([5, 10]);
        let veil = container(label)
            .center_x(Fill)
            .center_y(Fill)
            .style(move |_| container::Style {
                background: fill(Color {
                    a: if d.dark { 0.45 } else { 0.30 },
                    ..d.background
                }),
                border: d.border(11.),
                ..Default::default()
            });
        stack![files, opaque(veil)].into()
    }

    /// Emplacement de dépôt : une bande en travers d'un bord (barres), ou
    /// une colonne étroite (colonnes, sections).
    pub(super) fn spot(
        self,
        grab: &'a crate::layout::Grab,
        spot: Spot,
        horizontal: bool,
    ) -> El<'a> {
        let d = self.design;
        let hot = grab.target == Some(spot);
        let mut strip = container(glyph("plus", 13., d.accent))
            .center_x(Fill)
            .center_y(Fill)
            .style(move |_| container::Style {
                background: fill(Color {
                    a: if hot { 0.40 } else { 0.10 },
                    ..d.accent
                }),
                border: Border {
                    color: Color {
                        a: if hot { 1. } else { 0.55 },
                        ..d.accent
                    },
                    width: if hot { 2. } else { 1. },
                    radius: 8.0.into(),
                },
                ..Default::default()
            });
        strip = if horizontal {
            strip.width(Fill).height(if hot { 40 } else { 26 })
        } else {
            strip.width(if hot { 64 } else { 36 }).height(Fill)
        };
        mouse_area(strip)
            .on_enter(self.act(Action::Shell(ShellAction::ArrangeHover(spot))))
            .on_exit(self.act(Action::Shell(ShellAction::ArrangeLeave(spot))))
            .on_release(self.act(Action::Shell(ShellAction::ArrangeDrop(spot))))
            .into()
    }

    /// Bandeau du mode Disposition : ce qu'on y fait, et comment en sortir.
    pub(super) fn arrange_banner(self) -> El<'a> {
        let reset = self.app.settings.layout != crate::layout::Layout::default();
        let content = row![
            glyph("grip", 17., self.design.accent),
            column![
                self.body(self.tr_label("Layout")).font(self.design.typography.title),
                self.caption(self.tr_label(
                    "Drag a block to another edge or between two others; sidebar sections reorder too. Esc to finish."
                ))
                .wrapping(text::Wrapping::WordOrGlyph),
            ]
            .spacing(2)
            .width(Fill),
            self.button(
                self.body(self.tr_label("Reset layout")).color(if reset {
                    self.design.ink
                } else {
                    self.design.muted
                }),
                reset.then_some(Action::Shell(ShellAction::ArrangeReset)),
                false
            ),
            self.button(
                self.body(self.tr_label("Done")),
                Some(Action::Shell(ShellAction::Arrange(false))),
                true
            ),
        ]
        .spacing(10)
        .align_y(Alignment::Center);
        let d = self.design;
        container(content)
            .padding([7, 12])
            .width(Fill)
            .style(move |_| container::Style {
                background: fill(mix(d.surface, d.accent, 0.12)),
                border: Border {
                    color: d.accent,
                    width: 1.,
                    radius: 11.0.into(),
                },
                text_color: Some(d.ink),
                ..Default::default()
            })
            .into()
    }

    /// La barre latérale en mode Disposition : une prise pour la déplacer
    /// tout entière, et ses sections, toutes, à réordonner.
    pub(super) fn sidebar_arranged(self, browser: &'a Browser) -> El<'a> {
        let d = self.design;
        let settings = &self.app.settings;
        let shown = settings.sidebar && browser.size.width >= 700.;
        let held = self
            .grabbed(browser)
            .is_some_and(|grab| grab.piece == Piece::Block(Block::Sidebar));
        let handle = mouse_area(
            container(self.arrange_label(Block::Sidebar.glyph(), Block::Sidebar.label(), !shown))
                .center_x(Fill)
                .padding([4, 0]),
        )
        .on_press(
            self.act(Action::Shell(ShellAction::ArrangeGrab(Piece::Block(
                Block::Sidebar,
            )))),
        )
        .interaction(iced::mouse::Interaction::Grab);
        let grab = self
            .grabbed(browser)
            .filter(|grab| matches!(grab.piece, Piece::Section(_)));
        let mut sections = column![].spacing(5);
        for (index, &section) in settings.layout.sections.iter().enumerate() {
            if let Some(grab) = grab {
                sections = sections.push(self.spot(grab, Spot::Section(index), true));
            }
            let lifted = grab.is_some_and(|grab| grab.piece == Piece::Section(section));
            let card = container(
                row![
                    glyph("grip", 13., d.muted),
                    self.caption(self.tr_label(crate::layout::section_label(section)))
                        .font(d.typography.title)
                        .color(if lifted { d.muted } else { d.ink }),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
            )
            .padding([8, 10])
            .width(Fill)
            .style(move |_| container::Style {
                background: fill(if lifted {
                    mix(d.surface, d.accent, 0.20)
                } else {
                    d.surface
                }),
                border: d.border(8.),
                text_color: Some(d.ink),
                ..Default::default()
            });
            sections =
                sections.push(
                    mouse_area(card)
                        .on_press(self.act(Action::Shell(ShellAction::ArrangeGrab(
                            Piece::Section(section),
                        ))))
                        .interaction(iced::mouse::Interaction::Grab),
                );
        }
        if let Some(grab) = grab {
            sections =
                sections.push(self.spot(grab, Spot::Section(settings.layout.sections.len()), true));
        }
        let rail = column![
            handle,
            self.rule(),
            self.caption(self.tr_label("Sections")),
            scrollable(sections).height(Fill).width(Fill),
        ]
        .spacing(8)
        .height(Fill);
        container(rail)
            .padding(8)
            .width(settings.sidebar_width)
            .height(Fill)
            .style(move |_| container::Style {
                background: fill(mix(d.background, d.accent, if held { 0.22 } else { 0.07 })),
                border: Border {
                    color: d.accent,
                    width: if held { 2. } else { 1. },
                    radius: 11.0.into(),
                },
                text_color: Some(d.ink),
                ..Default::default()
            })
            .into()
    }

    /// Ce qui est glissé en mode Disposition, une fois le seuil franchi.
    pub(super) fn grabbed(self, browser: &'a Browser) -> Option<&'a crate::layout::Grab> {
        browser
            .arrange
            .as_ref()
            .and_then(|arrange| arrange.grab.as_ref())
            .filter(|grab| grab.active)
    }

    /// Étiquette qui suit le pointeur pendant le glissé d'un bloc.
    pub(super) fn arrange_chip(
        self,
        browser: &'a Browser,
        grab: &'a crate::layout::Grab,
    ) -> El<'a> {
        let (icon, title) = match grab.piece {
            Piece::Block(block) => (block.glyph(), block.label()),
            Piece::Section(section) => ("grip", crate::layout::section_label(section)),
        };
        container(self.arrange_label(icon, title, false))
            .padding(iced::Padding {
                // Près du bord droit, l'étiquette passe à gauche du pointeur.
                left: if grab.at.x + 260. > browser.size.width {
                    (grab.at.x - 240.).max(0.)
                } else {
                    grab.at.x + 16.
                },
                top: grab.at.y + 14.,
                ..iced::Padding::ZERO
            })
            .width(Fill)
            .height(Fill)
            .into()
    }
}
