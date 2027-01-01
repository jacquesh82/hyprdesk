//! Ce qu'on voit d'une fenêtre (MLG-452) : la barre des onglets, qui tient
//! lieu de barre de titre (comme gnome-terminal), les panneaux, les menus et
//! la carte « Fermer quand même ? ».

use crate::app::{App, BAR_HEIGHT, Chrome, Closing, Menu, Message, PANE_SPACING, Popup, Tab, Win};
use crate::complete::Kind;
use crate::config::CursorShape;
use crate::dock::{self, Drop};
use crate::shortcuts::{Action, Bound};
use crate::term::TermId;
use crate::tint::Tint;
use hyprdesk_i18n::tr;
use hyprterm_view::TerminalView;
use hyprterm_vt::screen::CursorShape as Shape;
use iced::widget::pane_grid::{self, Axis, PaneGrid};
use iced::widget::text::Wrapping;
use iced::widget::{
    Space, button, column, container, mouse_area, opaque, pin, row, stack, text, tooltip,
};
use iced::{
    Alignment, Background, Border, Color, Element, Length, Padding, Shadow, Vector, window,
};

/// Largeur d'un menu.
pub const MENU_WIDTH: f32 = 300.0;

/// Largeur d'un bouton de la barre (+, menu, fermer).
const BUTTON: f32 = 36.0;

const ITEM_HEIGHT: f32 = 30.0;

/// Rangée des teintes dans le menu d'un onglet : son titre, puis une case
/// par pastille (« aucune » comprise, elles se partagent la largeur).
const TINT_TITLE: f32 = 24.0;
const TINT_DOT: f32 = 16.0;

/// Liste de complétion (MLG-573) : largeur, hauteur d'une proposition,
/// nombre de propositions montrées à la fois, hauteur de la ligne d'aide.
const COMPLETE_WIDTH: f32 = 380.0;
const COMPLETE_ROW: f32 = 24.0;
const COMPLETE_ROWS: usize = 8;
const COMPLETE_HINT: f32 = 22.0;

/// Largeur d'un onglet : la place se partage, entre 72 et 220 pixels.
pub fn tab_width(win: &Win) -> f32 {
    let free = win.size.width - BUTTON * 3.0 - 64.0;
    (free / win.tabs.len().max(1) as f32).clamp(72.0, 220.0)
}

/// Bord gauche de l'onglet `i` (son menu s'ouvre dessous).
pub fn tab_x(win: &Win, i: usize) -> f32 {
    (i as f32 * tab_width(win)).min((win.size.width - MENU_WIDTH - 4.0).max(0.0))
}

pub fn window(app: &App, id: window::Id) -> Element<'_, Message> {
    let Some(win) = app.windows.get(&id) else {
        return Space::new().into();
    };
    let c = app.chrome;
    let body: Element<'_, Message> = match win.tab() {
        Some(tab) => panes(app, id, win, tab),
        None => Space::new().width(Length::Fill).height(Length::Fill).into(),
    };
    let mut layers = vec![body];
    if let Some(drop) = win.dropping
        && let Some(tab) = win.tab()
        && let Some(r) = dock::preview(drop, &dock::regions(&tab.panes, win.body(), PANE_SPACING))
    {
        layers.push(drop_preview(c, drop, r));
    }
    if let Some(p) = &app.popup
        && win.menu.is_none()
        && win.confirm.is_none()
        && let Some(tab) = win.tab()
        && tab.focused_term() == Some(p.term)
        && let Some(list) = completion(app, win, tab, p)
    {
        layers.push(list);
    }
    if let Some(m) = &win.menu {
        layers.push(
            mouse_area(Space::new().width(Length::Fill).height(Length::Fill))
                .on_press(Message::CloseMenu(id))
                .on_right_press(Message::CloseMenu(id))
                .into(),
        );
        layers.push(menu(app, id, win, m));
    }
    if let Some(f) = &win.find
        && win.tab().and_then(Tab::focused_term) == Some(f.term)
    {
        layers.push(crate::finder::view(c, id, f));
    }
    if let Some((text, _)) = &win.notice {
        layers.push(notice(c, text));
    }
    if let Some(p) = &win.picker {
        layers.push(crate::picker::view(c, id, p, win.body().height));
    }
    if let Some(conf) = &win.confirm {
        layers.push(confirm(c, id, conf));
    }
    let content = column![tab_bar(app, id, win), stack(layers)];
    container(content)
        .width(Length::Fill)
        .height(Length::Fill)
        .style(move |_| container::Style {
            text_color: Some(c.fg),
            ..Default::default()
        })
        .into()
}

/// Message passager, en bas de la fenêtre.
fn notice<'a>(c: Chrome, s: &'a str) -> Element<'a, Message> {
    container(
        container(text(s).size(13))
            .padding(Padding::from([8, 14]))
            .style(move |_| card(c)),
    )
    .width(Length::Fill)
    .height(Length::Fill)
    .align_x(Alignment::Center)
    .align_y(Alignment::End)
    .padding(16)
    .into()
}

/// Carte posée sur le terminal (recherche, sélecteur, message).
pub fn card(c: Chrome) -> container::Style {
    container::Style {
        background: Some(c.menu.into()),
        text_color: Some(c.fg),
        border: Border {
            color: c.border,
            width: 1.0,
            radius: 8.0.into(),
        },
        shadow: Shadow {
            color: Color::from_rgba(0.0, 0.0, 0.0, 0.35),
            offset: Vector::new(0.0, 4.0),
            blur_radius: 16.0,
        },
        ..Default::default()
    }
}

/// Champ de texte.
pub fn input(c: Chrome) -> iced::widget::text_input::Style {
    iced::widget::text_input::Style {
        background: c.tab_active.into(),
        border: Border {
            color: c.border,
            width: 1.0,
            radius: 6.0.into(),
        },
        icon: c.muted,
        placeholder: c.muted,
        value: c.fg,
        selection: Color { a: 0.4, ..c.accent },
    }
}

/// Ce que les plugins montrent du terminal qui a la main.
fn status<'a>(app: &'a App, win: &'a Win) -> Element<'a, Message> {
    let c = app.chrome;
    let mut r = row![].spacing(10).align_y(Alignment::Center);
    let shown = win
        .tab()
        .and_then(Tab::focused_term)
        .and_then(|t| app.plugins.status.get(&t));
    for s in shown.into_iter().flat_map(|m| m.values()).take(3) {
        let color = match s.state.as_str() {
            "active" => c.accent,
            "warning" | "error" => c.danger,
            _ => c.muted,
        };
        r = r.push(text(shorten(&s.text)).size(12).color(color));
    }
    r.into()
}

fn tab_bar<'a>(app: &'a App, id: window::Id, win: &'a Win) -> Element<'a, Message> {
    let c = app.chrome;
    let w = tab_width(win);
    let mut bar = row![].height(BAR_HEIGHT).align_y(Alignment::Center);
    // Un onglet d'une autre fenêtre irait à cette place de la barre.
    let insert = match win.dropping {
        Some(Drop::Tab(k)) => Some(k),
        Some(Drop::Center(_)) => Some(win.active + 1),
        _ => None,
    };
    let marker = move || {
        container(Space::new().width(3).height(BAR_HEIGHT - 12.0)).style(move |_| {
            container::Style {
                background: Some(c.accent.into()),
                border: Border {
                    radius: 2.0.into(),
                    ..Default::default()
                },
                ..Default::default()
            }
        })
    };
    for (i, tab) in win.tabs.iter().enumerate() {
        if insert == Some(i) {
            bar = bar.push(marker());
        }
        let active = i == win.active;
        // Onglet dont le menu est ouvert : marqué sans devenir le courant.
        let pointed = !active && matches!(win.menu, Some(Menu::Tab { index, .. }) if index == i);
        // Onglet visé par un onglet tiré : relâché, celui-ci s'y joint.
        let target = win.drag.is_some_and(|d| !d.out && d.onto == Some(i));
        let label = tab_label(app, tab);
        let tint = app.tab_tint(tab);
        let panes = tab.panes.len();
        let mark: Element<'_, Message> = if tab.bell {
            text("●").size(10).color(c.danger).into()
        } else if tab.activity {
            text("●").size(10).color(c.accent).into()
        } else {
            Space::new().width(0).into()
        };
        let count: Element<'_, Message> = if panes > 1 {
            text(format!("{panes}")).size(11).color(c.muted).into()
        } else {
            Space::new().width(0).into()
        };
        let close = button(text("×").size(15).line_height(1.0))
            .padding(Padding::from([2, 6]))
            .on_press(Message::CloseTabAt(id, i))
            .style(move |_, s| ghost(c, s));
        let inner = row![
            mark,
            container(text(label).size(13).wrapping(Wrapping::None).color(
                if active || pointed || target {
                    c.fg
                } else {
                    c.muted
                }
            ))
            .width(Length::Fill)
            .clip(true),
            count,
            close
        ]
        .spacing(6)
        .align_y(Alignment::Center)
        .padding(Padding::from([0, 8]).left(12));
        // Teinte : un trait de la couleur franche en haut de l'onglet, partagé
        // entre les teintes de ses terminaux s'ils n'ont pas la même.
        let tints = app.tab_tints(tab, win.body());
        let inner: Element<'_, Message> = if tints.is_empty() {
            inner.into()
        } else {
            let line = row(tints.into_iter().map(|t| {
                container(Space::new().width(Length::Fill).height(3))
                    .style(move |_| container::Style {
                        background: Some(tint_color(t).into()),
                        border: Border {
                            radius: 2.0.into(),
                            ..Default::default()
                        },
                        ..Default::default()
                    })
                    .into()
            }))
            .spacing(2);
            stack![
                container(inner)
                    .height(Length::Fill)
                    .align_y(Alignment::Center),
                container(line).padding(Padding::from([0, 8])),
            ]
            .into()
        };
        let cell = container(inner)
            .width(w)
            .height(Length::Fill)
            .align_y(Alignment::Center)
            .style(move |_| container::Style {
                background: if target {
                    Some(Background::from(Color { a: 0.3, ..c.accent }))
                } else if active {
                    // Du ton du terminal teinté, juste dessous.
                    Some(Background::from(tinted(c.tab_active, tint)))
                } else if pointed {
                    Some(Background::from(Color {
                        a: c.tab_active.a * 0.5,
                        ..c.tab_active
                    }))
                } else {
                    tint.map(|t| {
                        Background::from(Color {
                            a: 0.14,
                            ..tint_color(t)
                        })
                    })
                },
                border: Border {
                    color: if target {
                        c.accent
                    } else if active {
                        c.border
                    } else {
                        Color::TRANSPARENT
                    },
                    width: if target {
                        2.0
                    } else if active {
                        1.0
                    } else {
                        0.0
                    },
                    radius: iced::border::Radius::new(0).top(8),
                },
                ..Default::default()
            });
        let area = mouse_area(cell).on_press(Message::TabPress(id, i));
        // La position sous le pointeur ne sert qu'en tirant un onglet.
        let area = if win.drag.is_some_and(|d| d.pane.is_none()) {
            area.on_move(move |p| Message::TabMove(id, i, p.x))
        } else {
            area
        };
        bar = bar.push(
            area.on_middle_press(Message::CloseTabAt(id, i))
                .on_right_press(Message::TabMenu(id, i)),
        );
    }
    if insert.is_some_and(|k| k >= win.tabs.len()) {
        bar = bar.push(marker());
    }
    let icon = |s: &'static str, m: Message| {
        button(
            container(text(s).size(17).line_height(1.0))
                .center_x(Length::Fill)
                .center_y(Length::Fill),
        )
        .width(BUTTON)
        .height(BAR_HEIGHT - 6.0)
        .padding(0)
        .on_press(m)
        .style(move |_, st| ghost(c, st))
    };
    bar = bar
        .push(icon("+", Message::Do(id, Action::NewTab)))
        .push(if cfg!(windows) {
            Element::from(Space::new().width(Length::Fill).height(Length::Fill))
        } else {
            mouse_area(Space::new().width(Length::Fill).height(Length::Fill))
                .on_press(Message::Drag(id))
                .on_double_click(Message::ToggleMaximize(id))
                .into()
        })
        .push(status(app, win))
        .push(icon("≡", Message::AppMenu(id)));
    if cfg!(unix) {
        bar = bar.push(icon("×", Message::CloseRequested(id)));
    }
    bar = bar.push(Space::new().width(4));
    mouse_area(container(bar).style(move |_| container::Style {
        background: Some(c.bar.into()),
        ..Default::default()
    }))
    .on_exit(Message::BarExit(id))
    .into()
}

fn panes<'a>(
    app: &'a App,
    id: window::Id,
    win: &'a Win,
    tab: &'a crate::app::Tab,
) -> Element<'a, Message> {
    let c = app.chrome;
    let overlay = win.menu.is_some() || win.confirm.is_some() || win.picker.is_some();
    // Un panneau translucide laisse voir le bureau, pas le fond des panneaux.
    let clear = tab
        .panes
        .iter()
        .filter_map(|(_, id)| app.terms.get(id))
        .any(|t| app.profile_of(t).opacity < 1.0);
    let several = tab.panes.len() > 1 && tab.panes.maximized().is_none();
    let grid = PaneGrid::new(&tab.panes, move |pane, tid, _| {
        let tid = *tid;
        let Some(t) = app.terms.get(&tid) else {
            return pane_grid::Content::new(Space::new());
        };
        let active = pane == tab.focus;
        let profile = app.profile_of(t);
        let found = win.find.as_ref().filter(|f| f.term == tid);
        let view = TerminalView::new(&t.screen)
            .id(tid)
            .appearance(app.appearance(profile))
            .cursor_shape(match profile.cursor {
                CursorShape::Block => Shape::Block,
                CursorShape::Beam => Shape::Beam,
                CursorShape::Underline => Shape::Underline,
            })
            .matches(
                found.map_or(&[], |f| &f.matches),
                found.and_then(|f| f.current),
                c.accent,
            )
            .on_select(move |s| Message::Selected(tid, s))
            .on_animate(move || Message::Animate(tid))
            .on_hint(move |at| {
                app.plugins
                    .hint_at(&t.screen, at)
                    .map(|(n, s)| Message::Hint(tid, n, s))
            })
            .focused(win.focused)
            .active(active && !overlay && !found.is_some_and(|f| f.typing))
            .on_input(move |b| Message::Input(tid, b))
            .on_resize(move |g| Message::Resize(tid, g))
            .on_scroll(move |n| Message::Scroll(tid, n))
            .on_open(Message::OpenUrl)
            .on_path(move |paths| {
                crate::app::resolve_path(&paths, t.prompt_cwd().as_deref()).map(Message::ShowPath)
            })
            // La liste de complétion passe avant les raccourcis.
            .on_key(move |k, p, m| {
                app.complete_key(tid, k, m)
                    .or_else(|| app.shortcut(id, k, p, m))
            })
            .on_context(move |ctx| Message::Context(id, tid, ctx));
        let view = view.ghost(
            app.ghost
                .as_ref()
                .filter(|g| g.term == tid)
                .map(|g| g.suffix.as_str()),
        );
        let view = if app.options.completion {
            view.on_word(move |word| Message::Word(id, tid, word))
        } else {
            view
        };
        // Plusieurs panneaux : un liseré d'accent sur celui qui a le clavier.
        let ring = if several && active {
            c.accent
        } else {
            Color::TRANSPARENT
        };
        let framed = container(view).padding(1).style(move |_| container::Style {
            border: Border {
                color: ring,
                width: 1.0,
                radius: 0.0.into(),
            },
            ..Default::default()
        });
        let body: Element<'_, Message> = if several && !overlay && cfg!(unix) {
            stack![framed, grip(c, id, tid, active)].into()
        } else {
            framed.into()
        };
        // Le clavier suit la souris (MLG-727) : un message à l'entrée du
        // pointeur seulement, pas à chaque mouvement.
        let area = mouse_area(body);
        let area = if several && app.config.focus_follows_mouse {
            area.on_enter(Message::PaneHovered(id, pane))
        } else {
            area
        };
        pane_grid::Content::new(area)
    })
    .spacing(PANE_SPACING)
    .on_click(move |p| Message::PaneClicked(id, p))
    .on_resize(6, move |e| Message::PaneResized(id, e))
    .style(move |_| pane_grid::Style {
        hovered_region: pane_grid::Highlight {
            background: Background::Color(Color {
                a: 0.15,
                ..c.accent
            }),
            border: Border::default(),
        },
        picked_split: pane_grid::Line {
            color: c.accent,
            width: 2.0,
        },
        hovered_split: pane_grid::Line {
            color: c.accent,
            width: 2.0,
        },
    });
    container(grid)
        .width(Length::Fill)
        .height(Length::Fill)
        .style(move |_| container::Style {
            background: (!clear).then(|| c.border.into()),
            ..Default::default()
        })
        .into()
}

/// Côté de la poignée d'un panneau, et sa marge (verticale, horizontale).
pub const GRIP: f32 = 20.0;
pub const GRIP_MARGIN: (f32, f32) = (6.0, 8.0);

/// Poignée d'un panneau, en haut à droite : la tirer emmène le panneau
/// ailleurs (MLG-496), comme un onglet ; le clic droit ouvre son menu.
fn grip<'a>(
    c: Chrome,
    id: window::Id,
    tid: crate::term::TermId,
    active: bool,
) -> Element<'a, Message> {
    let dots = container(
        text("⠿")
            .size(14)
            .line_height(1.0)
            .font(iced::Font::with_name(crate::app::DEFAULT_FONT))
            .color(if active { c.accent } else { c.muted }),
    )
    .center_x(GRIP)
    .center_y(GRIP)
    .style(move |_| container::Style {
        background: Some(Color { a: 0.85, ..c.bar }.into()),
        border: Border {
            color: c.border,
            width: 1.0,
            radius: 5.0.into(),
        },
        ..Default::default()
    });
    let handle = mouse_area(dots)
        .on_press(Message::PaneGrip(id, tid))
        .on_right_press(Message::PaneMenu(id, tid))
        .interaction(iced::mouse::Interaction::Grab);
    let tip = container(text(tr("Glisser pour déplacer ce panneau")).size(12))
        .padding(Padding::from([4, 8]))
        .style(move |_| container::Style {
            background: Some(c.menu.into()),
            text_color: Some(c.fg),
            border: Border {
                color: c.border,
                width: 1.0,
                radius: 5.0.into(),
            },
            ..Default::default()
        });
    container(tooltip(handle, tip, tooltip::Position::Left))
        .width(Length::Fill)
        .align_x(Alignment::End)
        .padding(Padding::from([GRIP_MARGIN.0, GRIP_MARGIN.1]))
        .into()
}

/// Où irait l'onglet relâché ici : la moitié du panneau qu'il prendrait,
/// ou le panneau entier s'il s'ajoute en onglet.
fn drop_preview<'a>(c: Chrome, drop: Drop, r: iced::Rectangle) -> Element<'a, Message> {
    let label = container(text(tr(drop.label())).size(13).color(c.accent_fg))
        .padding(Padding::from([5, 12]))
        .style(move |_| container::Style {
            background: Some(c.accent.into()),
            border: Border {
                radius: 6.0.into(),
                ..Default::default()
            },
            ..Default::default()
        });
    let zone = container(label)
        .center_x(r.width)
        .center_y(r.height)
        .style(move |_| container::Style {
            background: Some(
                Color {
                    a: 0.22,
                    ..c.accent
                }
                .into(),
            ),
            border: Border {
                color: c.accent,
                width: 2.0,
                radius: 6.0.into(),
            },
            ..Default::default()
        });
    pin(zone).x(r.x).y(r.y).into()
}

/// Liste de complétion, sous le curseur du terminal qui a le clavier (au-
/// dessus s'il n'y a pas la place), alignée sur le début du mot en cours.
fn completion<'a>(
    app: &'a App,
    win: &'a Win,
    tab: &'a crate::app::Tab,
    p: &'a Popup,
) -> Option<Element<'a, Message>> {
    let c = app.chrome;
    let t = app.terms.get(&p.term)?;
    let region = *dock::regions(&tab.panes, win.body(), PANE_SPACING).get(&tab.focus)?;
    let s = &t.screen;
    let (cw, ch) = (s.cell_width.max(1) as f32, s.cell_height.max(1) as f32);
    // Le terminal est dans un cadre d'un pixel, puis sa marge.
    let pad = 1.0 + app.profile_of(t).padding;
    let start = s.cursor.x.saturating_sub(p.prefix.chars().count());
    let top = region.y + pad + s.cursor.y as f32 * ch;

    // Fenêtre de propositions montrées : elle suit le choix.
    let shown = p.items.len().min(COMPLETE_ROWS);
    let first = p
        .selected
        .map_or(0, |i| (i + 1).saturating_sub(shown))
        .min(p.items.len() - shown);
    let mono = iced::Font::with_name(crate::app::DEFAULT_FONT);
    let mut col = column![].width(Length::Fill);
    for (i, it) in p.items.iter().enumerate().skip(first).take(shown) {
        let chosen = p.selected == Some(i);
        let kind_color = match it.kind {
            _ if chosen => c.accent_fg,
            Kind::Dir | Kind::Command => c.accent,
            Kind::File | Kind::Word => c.muted,
        };
        let line = row![
            container(
                text(it.text.as_str())
                    .size(13)
                    .font(mono)
                    .wrapping(Wrapping::None)
            )
            .width(Length::Fill)
            .clip(true),
            text(tr(it.kind.label())).size(11).color(kind_color),
        ]
        .spacing(10)
        .align_y(Alignment::Center);
        col = col.push(
            button(line)
                .width(Length::Fill)
                .height(COMPLETE_ROW)
                .padding(Padding::from([0, 8]))
                .on_press(Message::CompletePick(p.term, i))
                .style(move |_, st| {
                    let hover = matches!(st, button::Status::Hovered | button::Status::Pressed);
                    button::Style {
                        background: if chosen {
                            Some(c.accent.into())
                        } else if hover {
                            Some(c.hover.into())
                        } else {
                            None
                        },
                        text_color: if chosen { c.accent_fg } else { c.fg },
                        border: Border {
                            radius: 4.0.into(),
                            ..Default::default()
                        },
                        ..Default::default()
                    }
                }),
        );
    }
    let hint = if p.selected.is_some() {
        tr("Entrée : valider · Haut, Bas : choisir · Échap : fermer")
    } else {
        tr("Bas : choisir une proposition")
    };
    let count = if p.items.len() > shown {
        match p.selected {
            Some(i) => format!("{}/{}", i + 1, p.items.len()),
            None => p.items.len().to_string(),
        }
    } else {
        String::new()
    };
    col = col.push(
        container(
            row![
                text(hint).size(11).color(c.muted).width(Length::Fill),
                text(count).size(11).color(c.muted)
            ]
            .align_y(Alignment::Center),
        )
        .height(COMPLETE_HINT)
        .padding(Padding::from([0, 8]))
        .align_y(Alignment::Center),
    );
    let height = shown as f32 * COMPLETE_ROW + COMPLETE_HINT + 10.0;
    let card = container(col)
        .width(COMPLETE_WIDTH)
        .padding(4)
        .style(move |_| container::Style {
            background: Some(c.menu.into()),
            text_color: Some(c.fg),
            border: Border {
                color: c.border,
                width: 1.0,
                radius: 8.0.into(),
            },
            shadow: Shadow {
                color: Color::from_rgba(0.0, 0.0, 0.0, 0.35),
                offset: Vector::new(0.0, 4.0),
                blur_radius: 16.0,
            },
            ..Default::default()
        });
    let body = win.body();
    let x = (region.x + pad + start as f32 * cw - 12.0)
        .clamp(0.0, (body.width - COMPLETE_WIDTH - 4.0).max(0.0));
    let below = top + ch + 2.0;
    let y = if below + height <= body.height {
        below
    } else {
        (top - height - 2.0).max(0.0)
    };
    Some(pin(opaque(card)).x(x).y(y).into())
}

enum Item {
    Entry(&'static str, Option<&'static str>, Option<Message>),
    /// Action, avec son raccourci du moment.
    Act(&'static str, Option<String>, Message),
    /// Action d'un plugin, libellé déjà traduit.
    Plugin(String, Option<String>, Message),
    /// Texte libre (nom d'une autre fenêtre).
    Owned(String, Option<Message>),
    /// Pastilles de teinte ; celle en vigueur est cerclée (`None` : les
    /// terminaux visés n'ont pas la même).
    Tints(Tinted, Option<Option<Tint>>),
    Sep,
}

/// Ce que teintent les pastilles d'un menu.
#[derive(Clone, Copy)]
enum Tinted {
    Term(TermId),
    /// L'onglet de ce rang ; `several` : il a plusieurs terminaux.
    Tab {
        index: usize,
        several: bool,
    },
}

impl Tinted {
    fn title(self) -> &'static str {
        match self {
            Tinted::Term(_) => tr("Teinte de ce terminal"),
            Tinted::Tab { several: true, .. } => tr("Teinte de tous ses terminaux"),
            Tinted::Tab { several: false, .. } => tr("Teinte"),
        }
    }

    fn message(self, w: window::Id, tint: Option<Tint>) -> Message {
        match self {
            Tinted::Term(t) => Message::TintTerm(t, tint),
            Tinted::Tab { index, .. } => Message::TintTab(w, index, tint),
        }
    }
}

/// Nom d'un onglet : le titre de son panneau courant.
fn tab_label(app: &App, tab: &Tab) -> String {
    tab.focused_term()
        .and_then(|t| app.terms.get(&t))
        .map(|t| {
            let l = t.label();
            if t.exited {
                tr!("{t} — terminé", t = l)
            } else {
                l
            }
        })
        .unwrap_or_default()
}

/// Caractères d'un titre cité dans une entrée de menu.
const MENU_TITLE_CHARS: usize = 20;

/// Titre raccourci pour tenir sur une ligne du menu.
fn shorten(title: &str) -> String {
    if title.chars().count() <= MENU_TITLE_CHARS {
        return title.to_owned();
    }
    let mut s: String = title.chars().take(MENU_TITLE_CHARS - 1).collect();
    s.push('…');
    s
}

fn menu<'a>(app: &'a App, id: window::Id, win: &'a Win, m: &Menu) -> Element<'a, Message> {
    use Action::*;
    let c = app.chrome;
    let key = |a: Action| app.keymap.label(&Bound::Action(a));
    let entry = |label: &'static str, a: Action, id| Item::Act(label, key(a), Message::Do(id, a));
    let focused = win.tab().and_then(|t| t.focused_term());
    let several = win.tab().is_some_and(|t| t.panes.len() > 1);
    let zoomed = win.tab().is_some_and(|t| t.panes.maximized().is_some());
    let (at, items) = match m {
        Menu::Term {
            at,
            link,
            path,
            selection,
            term,
            hint,
            plugins,
        } => {
            let mut v = Vec::new();
            v.push(Item::Entry(
                "Copier",
                Some("Ctrl+Maj+C"),
                selection.clone().map(Message::Copy),
            ));
            v.push(Item::Entry(
                "Coller",
                Some("Ctrl+Maj+V"),
                focused.map(Message::Paste),
            ));
            if let Some(path) = path {
                v.push(Item::Sep);
                v.push(Item::Entry(
                    "Afficher dans KFiles",
                    Some("Ctrl+clic"),
                    Some(Message::ShowPath(path.clone())),
                ));
                v.push(Item::Entry(
                    "Copier le chemin",
                    None,
                    Some(Message::Copy(path.display().to_string())),
                ));
            }
            if let Some(url) = link {
                v.push(Item::Sep);
                v.push(Item::Entry(
                    "Ouvrir le lien",
                    Some("Ctrl+clic"),
                    Some(Message::OpenUrl(url.clone())),
                ));
                v.push(Item::Entry(
                    "Copier l'adresse du lien",
                    None,
                    Some(Message::Copy(url.clone())),
                ));
            }
            if let Some((n, text)) = hint
                && let Some(h) = app.plugins.hints.get(*n)
            {
                v.push(Item::Sep);
                v.push(Item::Plugin(
                    h.label.clone(),
                    Some(tr("Ctrl+clic").to_owned()),
                    Message::Hint(*term, *n, text.clone()),
                ));
            }
            if !plugins.is_empty() {
                v.push(Item::Sep);
                for (p, n, label) in plugins {
                    v.push(Item::Owned(
                        label.clone(),
                        Some(Message::PluginMenu(*term, p.clone(), *n)),
                    ));
                }
            }
            v.push(Item::Sep);
            v.push(entry("Partager à droite", Split(Axis::Vertical), id));
            v.push(entry("Partager en bas", Split(Axis::Horizontal), id));
            if several {
                v.push(entry(
                    if zoomed {
                        "Rétablir les panneaux"
                    } else {
                        "Agrandir le panneau"
                    },
                    Zoom,
                    id,
                ));
            }
            v.push(entry("Fermer le panneau", ClosePane, id));
            v.push(Item::Sep);
            v.push(Item::Tints(
                Tinted::Term(*term),
                app.terms.get(term).map(|t| t.tint),
            ));
            v.push(Item::Sep);
            v.push(entry("Nouvel onglet", NewTab, id));
            v.push(entry("Nouvelle fenêtre", NewWindow, id));
            (*at, v)
        }
        Menu::Tab { index, at } => {
            let i = *index;
            let n = win.tabs.len();
            // Rejoindre l'onglet courant, nommé.
            let join = match win.tab() {
                Some(t) if win.active != i => Item::Owned(
                    tr!("Partager avec « {t} »", t = shorten(&tab_label(app, t))),
                    Some(Message::JoinTab(id, i, win.active)),
                ),
                _ => Item::Entry("Partager avec l'onglet actif", None, None),
            };
            let mut v = vec![
                entry("Nouvel onglet", NewTab, id),
                Item::Sep,
                Item::Entry(
                    "Déplacer à gauche",
                    None,
                    (i > 0).then_some(Message::MoveTabAt(id, i, -1)),
                ),
                Item::Entry(
                    "Déplacer à droite",
                    None,
                    (i + 1 < n).then_some(Message::MoveTabAt(id, i, 1)),
                ),
                join,
                Item::Entry(
                    "Détacher dans une nouvelle fenêtre",
                    None,
                    (n > 1).then_some(Message::DetachTab(id, i)),
                ),
            ];
            for other in app.windows.keys().filter(|w| **w != id) {
                let title = tr!("Déplacer vers « {t} »", t = shorten(&app.title(*other)));
                v.push(Item::Owned(title, Some(Message::MoveTabTo(id, i, *other))));
            }
            let mut tints = win
                .tabs
                .get(i)
                .into_iter()
                .flat_map(|t| t.panes.iter())
                .filter_map(|(_, id)| app.terms.get(id).map(|t| t.tint));
            let first = tints.next();
            let same = tints.all(|t| Some(t) == first);
            v.push(Item::Sep);
            let of = Tinted::Tab {
                index: i,
                several: win.tabs.get(i).is_some_and(|t| t.panes.len() > 1),
            };
            v.push(Item::Tints(of, first.filter(|_| same)));
            v.push(Item::Sep);
            v.push(Item::Act(
                "Fermer l'onglet",
                key(CloseTab),
                Message::CloseTabAt(id, i),
            ));
            (*at, v)
        }
        Menu::Pane { term, at } => {
            let mut v = vec![
                entry("Partager à droite", Split(Axis::Vertical), id),
                entry("Partager en bas", Split(Axis::Horizontal), id),
                entry("Agrandir le panneau", Zoom, id),
                Item::Sep,
                Item::Entry(
                    "Déplacer dans un nouvel onglet",
                    None,
                    Some(Message::MovePane(
                        id,
                        *term,
                        Some((id, Drop::Tab(win.active + 1))),
                    )),
                ),
                Item::Entry(
                    "Détacher dans une nouvelle fenêtre",
                    None,
                    Some(Message::MovePane(id, *term, None)),
                ),
            ];
            for (other, to) in app.windows.iter().filter(|(w, _)| **w != id) {
                let title = tr!("Déplacer vers « {t} »", t = shorten(&app.title(*other)));
                let end = Drop::Tab(to.tabs.len());
                v.push(Item::Owned(
                    title,
                    Some(Message::MovePane(id, *term, Some((*other, end)))),
                ));
            }
            v.push(Item::Sep);
            v.push(Item::Tints(
                Tinted::Term(*term),
                app.terms.get(term).map(|t| t.tint),
            ));
            v.push(Item::Sep);
            v.push(entry("Fermer le panneau", ClosePane, id));
            (*at, v)
        }
        Menu::App { at } => {
            let mut v = vec![
                entry("Nouvel onglet", NewTab, id),
                entry("Nouvelle fenêtre", NewWindow, id),
                entry("Nouvel onglet avec un profil…", ChooseProfile, id),
                Item::Sep,
                entry("Partager à droite", Split(Axis::Vertical), id),
                entry("Partager en bas", Split(Axis::Horizontal), id),
                Item::Sep,
                entry("Enregistrer la composition…", SaveLayout, id),
                entry("Ouvrir une composition…", OpenLayout, id),
                Item::Sep,
                entry("Agrandir le texte", FontBigger, id),
                entry("Réduire le texte", FontSmaller, id),
                entry("Taille normale", FontReset, id),
                Item::Sep,
                entry(
                    if win.fullscreen {
                        "Quitter le plein écran"
                    } else {
                        "Plein écran"
                    },
                    Fullscreen,
                    id,
                ),
                Item::Sep,
                entry("Palette de commandes…", Palette, id),
                entry("Préférences…", Preferences, id),
                Item::Sep,
                Item::Entry("Fermer la fenêtre", None, Some(Message::CloseRequested(id))),
            ];
            // Ce que les plugins proposent (recherche, sessions, trousseau).
            let mut actions: Vec<Item> = app
                .plugins
                .actions()
                .into_iter()
                .map(|(p, a, label, _)| {
                    let key = app.keymap.label(&Bound::Plugin(p.clone(), a.clone()));
                    Item::Plugin(label, key, Message::PluginAction(id, p, a))
                })
                .collect();
            if !actions.is_empty() {
                actions.push(Item::Sep);
                v.splice(4..4, actions);
            }
            (*at, v)
        }
    };
    let height: f32 = items
        .iter()
        .map(|i| match i {
            Item::Sep => 9.0,
            Item::Tints(..) => TINT_TITLE + ITEM_HEIGHT,
            _ => ITEM_HEIGHT,
        })
        .sum::<f32>()
        + 10.0;
    let mut col = column![].width(Length::Fill);
    for it in items {
        col = col.push(match it {
            Item::Sep => container(container(Space::new().width(Length::Fill).height(1)).style(
                move |_| container::Style {
                    background: Some(c.border.into()),
                    ..Default::default()
                },
            ))
            .padding(Padding::from([4, 6]))
            .into(),
            Item::Entry(label, short, msg) => {
                let short = short.map(|s| tr(s).to_owned());
                item(c, id, tr(label).to_owned(), short, msg)
            }
            Item::Act(label, short, msg) => item(c, id, tr(label).to_owned(), short, Some(msg)),
            Item::Plugin(label, short, msg) => item(c, id, label, short, Some(msg)),
            Item::Owned(label, msg) => item(c, id, label, None, msg),
            Item::Tints(of, current) => tints(c, id, of, current),
        });
    }
    let body_h = win.body().height;
    // Plus long que la fenêtre : il défile.
    let col: Element<'a, Message> = if height + 4.0 > body_h {
        iced::widget::scrollable(col)
            .height((body_h - 14.0).max(ITEM_HEIGHT))
            .into()
    } else {
        col.into()
    };
    let card = container(col)
        .width(MENU_WIDTH)
        .padding(5)
        .style(move |_| container::Style {
            background: Some(c.menu.into()),
            text_color: Some(c.fg),
            border: Border {
                color: c.border,
                width: 1.0,
                radius: 8.0.into(),
            },
            shadow: Shadow {
                color: Color::from_rgba(0.0, 0.0, 0.0, 0.35),
                offset: Vector::new(0.0, 4.0),
                blur_radius: 16.0,
            },
            ..Default::default()
        });
    // Position dans la zone des panneaux, gardée dans la fenêtre.
    let x =
        at.x.clamp(0.0, (win.size.width - MENU_WIDTH - 4.0).max(0.0));
    let y = (at.y - BAR_HEIGHT).clamp(0.0, (body_h - height - 4.0).max(0.0));
    pin(card).x(x).y(y).into()
}

fn tint_color(t: Tint) -> Color {
    let v = t.rgb();
    Color::from_rgb8((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

/// Une couleur de l'interface, mêlée à la teinte comme le fond du terminal.
fn tinted(base: Color, tint: Option<Tint>) -> Color {
    let Some(t) = tint else {
        return base;
    };
    let [r, g, b, _] = base.into_rgba8();
    let v = t.over((r as u32) << 16 | (g as u32) << 8 | b as u32);
    Color {
        a: base.a,
        ..Color::from_rgb8((v >> 16) as u8, (v >> 8) as u8, v as u8)
    }
}

/// Teintes de ce que dit `of` : « aucune », puis une pastille par couleur.
fn tints<'a>(
    c: Chrome,
    id: window::Id,
    of: Tinted,
    current: Option<Option<Tint>>,
) -> Element<'a, Message> {
    let choices = std::iter::once(None).chain(Tint::ALL.into_iter().map(Some));
    let mut dots = row![].width(Length::Fill);
    for tint in choices {
        let chosen = current == Some(tint);
        let dot = container(
            text(if tint.is_none() { "×" } else { "" })
                .size(13)
                .line_height(1.0)
                .color(c.muted),
        )
        .center_x(TINT_DOT)
        .center_y(TINT_DOT)
        .style(move |_| container::Style {
            background: tint.map(|t| tint_color(t).into()),
            border: Border {
                color: if tint.is_some() {
                    Color::TRANSPARENT
                } else {
                    c.muted
                },
                width: if tint.is_some() { 0.0 } else { 1.0 },
                radius: (TINT_DOT / 2.0).into(),
            },
            ..Default::default()
        });
        let msg = Message::Pick(id, Box::new(of.message(id, tint)));
        let cell = button(container(dot).center(Length::Fill))
            .width(TINT_DOT + 10.0)
            .height(TINT_DOT + 10.0)
            .padding(0)
            .on_press(msg)
            .style(move |_, s| {
                let hover = matches!(s, button::Status::Hovered | button::Status::Pressed);
                button::Style {
                    background: hover.then(|| c.hover.into()),
                    border: Border {
                        color: if chosen {
                            c.fg
                        } else if hover {
                            c.muted
                        } else {
                            Color::TRANSPARENT
                        },
                        width: if chosen { 2.0 } else { 1.0 },
                        radius: (TINT_DOT / 2.0 + 5.0).into(),
                    },
                    ..Default::default()
                }
            });
        let name = container(text(tint.map_or(tr("Aucune teinte"), Tint::label)).size(12))
            .padding(Padding::from([4, 8]))
            .style(move |_| container::Style {
                background: Some(c.bar.into()),
                text_color: Some(c.fg),
                border: Border {
                    color: c.border,
                    width: 1.0,
                    radius: 5.0.into(),
                },
                ..Default::default()
            });
        dots = dots.push(
            container(tooltip(cell, name, tooltip::Position::Bottom))
                .center_x(Length::Fill)
                .center_y(ITEM_HEIGHT),
        );
    }
    column![
        container(text(of.title()).size(12).color(c.muted))
            .height(TINT_TITLE)
            .padding(Padding::from([0, 10]))
            .align_y(Alignment::Center),
        dots
    ]
    .into()
}

fn item<'a>(
    c: Chrome,
    id: window::Id,
    label: String,
    short: Option<String>,
    msg: Option<Message>,
) -> Element<'a, Message> {
    let enabled = msg.is_some();
    let content = row![
        text(label)
            .size(13)
            .width(Length::Fill)
            .wrapping(Wrapping::None)
            .color(if enabled {
                c.fg
            } else {
                Color { a: 0.4, ..c.fg }
            }),
        text(short.unwrap_or_default()).size(12).color(c.muted),
    ]
    .align_y(Alignment::Center);
    button(content)
        .width(Length::Fill)
        .height(ITEM_HEIGHT)
        .padding(Padding::from([0, 10]))
        .on_press_maybe(msg.map(|m| Message::Pick(id, Box::new(m))))
        .style(move |_, s| match s {
            button::Status::Hovered | button::Status::Pressed => button::Style {
                background: Some(c.accent.into()),
                text_color: c.accent_fg,
                border: Border {
                    radius: 5.0.into(),
                    ..Default::default()
                },
                ..Default::default()
            },
            _ => button::Style {
                text_color: c.fg,
                ..Default::default()
            },
        })
        .into()
}

fn confirm<'a>(c: Chrome, id: window::Id, conf: &crate::app::Confirm) -> Element<'a, Message> {
    let title = match conf.what {
        Closing::Pane => tr("Fermer ce terminal ?"),
        Closing::Tab(_) => tr("Fermer cet onglet ?"),
        Closing::Window => tr("Fermer cette fenêtre ?"),
    };
    let body = tr!(
        "Un programme tourne encore : {p}. Fermer l'arrêtera.",
        p = conf.programs.join(", ")
    );
    let btn = |label: &'static str, yes: bool| {
        button(text(tr(label)).size(13))
            .padding(Padding::from([7, 16]))
            .on_press(Message::Confirm(id, yes))
            .style(move |_, s| {
                let hover = matches!(s, button::Status::Hovered | button::Status::Pressed);
                let (bg, fg) = if yes {
                    (c.danger, Color::WHITE)
                } else if hover {
                    (c.hover, c.fg)
                } else {
                    (c.bar, c.fg)
                };
                button::Style {
                    background: Some(
                        Color {
                            a: if hover || yes { 1.0 } else { 0.9 },
                            ..bg
                        }
                        .into(),
                    ),
                    text_color: fg,
                    border: Border {
                        color: c.border,
                        width: if yes { 0.0 } else { 1.0 },
                        radius: 6.0.into(),
                    },
                    ..Default::default()
                }
            })
    };
    let card = container(
        column![
            text(title).size(16),
            text(body).size(13).color(c.muted),
            row![
                Space::new().width(Length::Fill),
                btn("Annuler", false),
                btn("Fermer", true)
            ]
            .spacing(8)
        ]
        .spacing(12),
    )
    .width(400)
    .padding(20)
    .style(move |_| container::Style {
        background: Some(c.menu.into()),
        text_color: Some(c.fg),
        border: Border {
            color: c.border,
            width: 1.0,
            radius: 10.0.into(),
        },
        shadow: Shadow {
            color: Color::from_rgba(0.0, 0.0, 0.0, 0.4),
            offset: Vector::new(0.0, 6.0),
            blur_radius: 24.0,
        },
        ..Default::default()
    });
    opaque(
        container(card)
            .center(Length::Fill)
            .style(|_| container::Style {
                background: Some(Color::from_rgba(0.0, 0.0, 0.0, 0.45).into()),
                ..Default::default()
            }),
    )
}

fn ghost(c: Chrome, s: button::Status) -> button::Style {
    let hover = matches!(s, button::Status::Hovered | button::Status::Pressed);
    button::Style {
        background: hover.then(|| c.hover.into()),
        text_color: if hover { c.fg } else { c.muted },
        border: Border {
            radius: 6.0.into(),
            ..Default::default()
        },
        ..Default::default()
    }
}
