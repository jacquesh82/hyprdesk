use crate::keymap::Command;
use crate::{
    app::{
        App, Message, ROW_THUMBNAILS, THUMB_LARGE, THUMB_SMALL, column_scroll_id, film_id,
        input_id, location_label, palette_actions, scroll_id, thumb_edge,
    },
    browser::{
        Action, Admin, Browser, Dialog, FILM_PITCH, FileAction, GRID_PADDING, LIST_PADDING, Look,
        Magnify, Menu, NavAction, NetAction, PanelAction, PeekAction, PickAction, PrefAction,
        Route, ServiceAction, ShellAction, Slot, Tab, TabAction, TagAction, TextCommand,
        grid_columns, grid_pitch, list_pitch, visible,
    },
    config::Appearance,
    filename::Filename,
    layout::{Block, Edge, Piece, Spot},
    locale::Lang,
    model::{
        Entry, Kind, Mode, Place, Sort, byte_size, date, decode_path, display_name, valid_name,
    },
    operations::{Collision, Operation},
    plugins::{Protocol, SearchBackend},
    preview::{self, Preview},
    theme::{Design, fill, mix},
    zoom::{Magnifier, Scale, Zoom},
};
use iced::{
    Alignment, Border, Color, ContentFit, Element, Fill, Radians, Rotation, alignment,
    widget::{
        self, Space, button, column, container, mouse_area, opaque, row, scrollable, sensor,
        slider, stack, svg, text, text_input, toggler, tooltip,
    },
    window,
};
use std::{
    borrow::Cow,
    path::{Path, PathBuf},
};

mod archive;
mod arrange;
mod chooser;
mod dialogs;
mod info;
mod inspector;
#[cfg(test)]
pub(crate) use inspector::path_segments;
mod menus;
mod quicklook;
mod services;
mod settings;
mod sidebar;
mod tabs;
mod toolbar;
mod views;

pub fn view(app: &App, id: window::Id) -> Element<'_, Message> {
    let ui = Ui {
        app,
        id,
        design: app.design,
        lang: app.lang,
    };
    if let Some(browser) = app.browsers.get(&id) {
        crate::pointer::pointer(ui.browser(browser), move |event| {
            Message::Pointer(id, event)
        })
        .tracking(browser.tracks_pointer())
        .into()
    } else if let Some(look) = app.looks.get(&id) {
        ui.quicklook(look)
    } else if let Some(view) = app.archives.get(&id) {
        container(ui.archive(view)).padding(8).into()
    } else {
        Space::new().into()
    }
}

type El<'a> = Element<'a, Message>;

/// Entrée de menu : libellé (traduit au rendu s'il est fixe, tel quel s'il
/// est composé, comme « Ouvrir avec Firefox »), raccourci, action, ton.
type MenuItem = (Cow<'static, str>, Option<&'static str>, Action, Tone);

/// Ce qu'une entrée de menu fait remarquer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tone {
    Plain,
    /// Elle détruit.
    Danger,
    /// L'application par défaut, en gras.
    Default,
}

#[derive(Clone, Copy)]
struct Ui<'a> {
    app: &'a App,
    id: window::Id,
    design: Design,
    lang: Lang,
}

impl<'a> Ui<'a> {
    fn act(self, action: Action) -> Message {
        Message::Act(self.id, action)
    }

    fn tr_label(self, label: &'static str) -> &'static str {
        self.lang.get(label)
    }

    /// Le raccourci d'une commande dans le jeu choisi (MLG-559).
    fn keys(self, command: Command) -> Option<&'static str> {
        self.app.settings.keymap.label(command, self.lang)
    }

    /// Bulle d'un bouton : son nom, et son raccourci s'il en a un.
    fn hinted(self, label: &'static str, command: Command) -> &'static str {
        match self.keys(command) {
            Some(keys) => crate::keymap::intern(format!("{} · {keys}", self.tr_label(label))),
            None => label,
        }
    }

    /// Les couleurs de la fenêtre pour le panneau des partitions.
    fn partitions(self) -> hyprdesk_partitions::panneau::Style {
        let d = self.design;
        hyprdesk_partitions::panneau::Style {
            surface: d.surface,
            releve: d.background,
            encre: d.ink,
            discret: d.muted,
            trait_: d.line,
            accent: d.accent,
            alerte: d.warning,
            danger: d.danger,
            succes: d.success,
            police: d.typography.body,
            gras: d.typography.title,
            taille: d.typography.body_size,
        }
    }

    fn size(self) -> f32 {
        self.design.typography.body_size
    }

    /// Libellé d'une entrée de menu, au ton qu'elle demande.
    fn menu_label(self, label: Cow<'static, str>, tone: Tone) -> widget::Text<'a> {
        let d = self.design;
        let body = d.typography.body;
        text(label)
            .font(match tone {
                Tone::Default => iced::Font {
                    weight: iced::font::Weight::Bold,
                    ..body
                },
                _ => body,
            })
            .color(if tone == Tone::Danger {
                d.danger
            } else {
                d.ink
            })
    }

    fn caption(self, value: impl widget::text::IntoFragment<'a>) -> widget::Text<'a> {
        text(value)
            .size(self.design.typography.caption_size)
            .font(self.design.typography.body)
            .color(self.design.muted)
    }

    fn body(self, value: impl widget::text::IntoFragment<'a>) -> widget::Text<'a> {
        text(value)
            .size(self.size())
            .font(self.design.typography.body)
            .color(self.design.ink)
    }

    fn heading(self, value: impl widget::text::IntoFragment<'a>) -> widget::Text<'a> {
        self.body(value)
            .size(self.design.typography.title_size)
            .font(self.design.typography.title)
    }

    fn panel(
        self,
        content: impl Into<El<'a>>,
        background: Color,
        radius: f32,
    ) -> widget::Container<'a, Message> {
        let design = self.design;
        container(content).style(move |_| container::Style {
            background: fill(background),
            border: design.border(radius),
            text_color: Some(design.ink),
            ..Default::default()
        })
    }

    fn rule(self) -> El<'a> {
        let line = self.design.line;
        container(Space::new())
            .height(1)
            .width(Fill)
            .style(move |_| container::Style {
                background: fill(line),
                ..Default::default()
            })
            .into()
    }

    fn button(
        self,
        content: impl Into<El<'a>>,
        action: Option<Action>,
        selected: bool,
    ) -> widget::Button<'a, Message> {
        let d = self.design;
        button(content)
            .on_press_maybe(action.map(|action| self.act(action)))
            .padding([5, 8])
            .style(move |_, status| {
                let (background, border, text) = match status {
                    button::Status::Disabled => (None, Color::TRANSPARENT, d.muted),
                    button::Status::Pressed => (fill(d.selection), d.accent, d.ink),
                    button::Status::Hovered => (fill(mix(d.raised, d.accent, 0.13)), d.line, d.ink),
                    _ if selected => (fill(d.selection), mix(d.line, d.accent, 0.52), d.ink),
                    _ => (None, Color::TRANSPARENT, d.ink),
                };
                button::Style {
                    background,
                    text_color: text,
                    border: Border {
                        color: border,
                        width: 1.,
                        radius: 7.0.into(),
                    },
                    ..Default::default()
                }
            })
    }

    fn control(self, label: &'static str, action: Action) -> widget::Button<'a, Message> {
        self.button(
            text(self.tr_label(label)).size(self.size()),
            Some(action),
            false,
        )
    }

    fn glyph(
        self,
        name: &'static str,
        action: Option<Action>,
        hint: &'static str,
        selected: bool,
    ) -> El<'a> {
        let color = if action.is_none() {
            self.design.muted
        } else if selected {
            self.design.accent
        } else {
            self.design.ink
        };
        let button = self
            .button(glyph(name, 17., color), action, selected)
            .width(34)
            .height(33);
        tooltip(
            button,
            self.panel(
                self.body(self.tr_label(hint)).size(12),
                self.design.raised,
                7.,
            )
            .padding([5, 8]),
            tooltip::Position::Bottom,
        )
        .gap(6)
        .into()
    }

    /// Ctrl+molette : zoom plutôt que défilement. La couche du dessus ne
    /// prend la molette que pendant que Ctrl est tenu (`on`) ; elle reste là
    /// sinon, pour que le contenu garde son état.
    fn wheel_zoom(
        self,
        content: El<'a>,
        on: bool,
        action: impl Fn(iced::mouse::ScrollDelta) -> Action + 'a,
    ) -> El<'a> {
        let mut wheel = mouse_area(Space::new().width(Fill).height(Fill));
        if on {
            wheel = wheel.on_scroll(move |delta| self.act(action(delta)));
        }
        stack![content, wheel].width(Fill).height(Fill).into()
    }

    fn browser(self, browser: &'a Browser) -> El<'a> {
        let arranging = browser.arrange.is_some();
        let mut files = row![].height(Fill).width(Fill).spacing(8);
        for (index, pane) in browser.panes.iter().enumerate() {
            let tab = pane.tab();
            // Clic droit sur le fond : menu du dossier. Un élément cliqué
            // capture l'appui et ouvre le sien.
            let content = self.wheel_zoom(
                self.content(tab),
                browser.modifiers.control(),
                move |delta| Action::Tab(TabAction::Zoom(Some(index), Zoom::Wheel(delta))),
            );
            let mut body = mouse_area(content)
                .on_right_press(self.act(Action::Pick(PickAction::BackgroundMenu(index))));
            // Déposé sur le fond (ou sur un fichier) : dans le dossier affiché.
            if self.dragging().is_some() {
                body = body.on_release(self.act(Action::File(FileAction::DropOnPane(index))));
            }
            let content = column![self.pane_header(browser, index, tab), self.rule(), body,]
                .height(Fill)
                .width(Fill);
            files = files.push(
                self.panel(content, self.design.surface, 11.)
                    .clip(true)
                    .width(Fill)
                    .height(Fill),
            );
        }
        // Les fichiers restent au centre ; les blocs se rangent sur les
        // quatre bords selon la disposition (MLG-563).
        let files: El<'a> = if arranging {
            self.arrange_center(files.into())
        } else {
            files.into()
        };
        let mut middle = widget::Row::with_children(self.edge(browser, Edge::Left))
            .height(Fill)
            .spacing(8);
        middle = middle.push(files);
        middle = middle.extend(self.edge(browser, Edge::Right));
        let mut body = column![].width(Fill).height(Fill).spacing(8);
        if arranging {
            body = body.push(self.arrange_banner());
        }
        body = body.extend(self.edge(browser, Edge::Top));
        if browser.path_input.is_some() || (browser.show_search && browser.size.width < 850.) {
            body = body.push(self.inline_input(browser));
        }
        body = body.push(middle).extend(self.edge(browser, Edge::Bottom));
        if let Some(chooser) = &browser.chooser {
            body = body.push(self.chooser_bar(chooser));
        }
        let base: El<'a> = container(body)
            .padding([9, 10])
            .width(Fill)
            .height(Fill)
            .into();
        let base = match self.dragging() {
            Some(drag) => stack![base, self.drag_chip(drag)].into(),
            None => base,
        };
        let base = match self.grabbed(browser) {
            Some(grab) => stack![base, self.arrange_chip(browser, grab)].into(),
            None => base,
        };
        if let Some(Dialog::Context { at, menu }) = &browser.dialog {
            return self.context_menu(base, browser, *at, *menu);
        }
        if let Some(dialog) = &browser.dialog {
            let darken = Color {
                a: if self.design.dark { 0.59 } else { 0.33 },
                ..self.design.background
            };
            let card = self.dialog(browser, dialog);
            let shell = container(card)
                .center_x(Fill)
                .center_y(Fill)
                .padding(18)
                .style(move |_| container::Style {
                    background: fill(darken),
                    ..Default::default()
                });
            stack![base, opaque(shell)].into()
        } else {
            base
        }
    }
}

fn one_line<'a>(name: impl widget::text::IntoFragment<'a>, size: f32) -> widget::Text<'a> {
    text(name).size(size).wrapping(text::Wrapping::None)
}

/// `value` raccourci en son milieu. La fin reste lisible, même courte :
/// souvent un numéro et l'extension, seuls à distinguer deux noms.
fn short(value: &str, limit: usize) -> String {
    let characters = value.chars().count();
    if characters <= limit {
        return value.into();
    }
    let right = (limit / 3)
        .max(8.min(limit / 2))
        .min(limit.saturating_sub(1));
    let left = limit.saturating_sub(right + 1);
    format!(
        "{}…{}",
        value.chars().take(left).collect::<String>(),
        value.chars().skip(characters - right).collect::<String>()
    )
}

fn file_icon<'a>(kind: Kind, edge: f32) -> El<'a> {
    let data: &'static [u8] = match kind {
        Kind::Directory => include_bytes!("../../../../crates/hyprdesk-files/assets/folder.svg"),
        Kind::Image => include_bytes!("../../../../crates/hyprdesk-files/assets/image.svg"),
        Kind::Text => include_bytes!("../../../../crates/hyprdesk-files/assets/text.svg"),
        Kind::Pdf => include_bytes!("../../../../crates/hyprdesk-files/assets/pdf.svg"),
        Kind::Media => include_bytes!("../../../../crates/hyprdesk-files/assets/media.svg"),
        Kind::Archive => include_bytes!("../../../../crates/hyprdesk-files/assets/archive.svg"),
        Kind::Special | Kind::File => {
            include_bytes!("../../../../crates/hyprdesk-files/assets/file.svg")
        }
    };
    svg(svg::Handle::from_memory(data))
        .width(edge)
        .height(edge)
        .into()
}

fn glyph<'a>(name: &'static str, edge: f32, color: Color) -> El<'a> {
    let paths = match name {
        "left" => "M19 12H5m0 0 6-6m-6 6 6 6",
        "right" => "M5 12h14m0 0-6-6m6 6-6 6",
        "up" => "M12 19V5m0 0-6 6m6-6 6 6",
        "reload" => "M20 12a8 8 0 1 1-2.34-5.66M20 4v5h-5",
        "down" => "m6 9 6 6 6-6",
        "chevron" => "m9 6 6 6-6 6",
        "home" => "M3 10 12 3l9 7v10H3zm6 10v-6h6v6",
        "recent" => "M21 12a9 9 0 1 1-18 0 9 9 0 0 1 18 0zM12 7v5l3 2",
        "folder" => "M3 7h7l2 2h9v11H3z",
        "file" => "M6 3h8l4 4v14H6zm8 0v5h4M9 12h6m-6 4h6",
        "grid" => "M4 4h6v6H4zm10 0h6v6h-6zM4 14h6v6H4zm10 0h6v6h-6z",
        "list" => "M4 6h1m4 0h11M4 12h1m4 0h11M4 18h1m4 0h11",
        "columns" => "M3 4h18v16H3zm6 0v16m6-16v16",
        "gallery" => "M4 4h16v11H4zm0 15h3m3 0h4m3 0h3M7 12l3-3 3 3 2-2 2 2",
        "split" => "M3 4h18v16H3zm9 0v16M6 8h3m6 0h3",
        "sidebar" => "M3 4h18v16H3zm6 0v16M5 8h2m-2 4h2",
        "search" => "M17 10a7 7 0 1 1-14 0 7 7 0 0 1 14 0zm-2 5 5 5",
        "info" => "M21 12a9 9 0 1 1-18 0 9 9 0 0 1 18 0zM12 11v6m0-10v.1",
        "plus" => "M12 5v14M5 12h14",
        "minus" => "M5 12h14",
        "close" => "m6 6 12 12M6 18 18 6",
        "dots" => "M5 12h.1m6.9 0h.1m6.9 0h.1",
        // Trier et filtrer : trois traits de plus en plus courts.
        "sort" => "M4 7h16M7 12h10m-7 5h4",
        "star" => "m12 3 3 6 7 1-5 5 1 6-6-3-6 3 1-6-5-5 7-1z",
        "disk" => "M4 6h16l1 11H3zm-1 11v3h18v-3m-5 1h2",
        "eject" => "M5 15 12 5l7 10zM5 19h14",
        "trash" => "M4 6h16m-13 0 1 15h8l1-15M9 6V3h6v3m-5 4v7m4-7v7",
        "path" => "M5 4h14v16H5zm4 4 3 3-3 3m5 0h3",
        "music" => {
            "M9 18V6l11-3v13M9 18a3 3 0 1 1-6 0 3 3 0 0 1 6 0zm11-2a3 3 0 1 1-6 0 3 3 0 0 1 6 0z"
        }
        "play" => "M4 5h16v14H4zm6 4 5 3-5 3z",
        "pause" => "M8 5v14m8-14v14",
        "resume" => "M7 4.5 19 12 7 19.5z",
        "stop" => "M6 6h12v12H6z",
        "activity" => "M3 13h4l3-7 4 12 3-5h4",
        // Prise de glissé : six points (MLG-563).
        "grip" => "M9 6h.01M15 6h.01M9 12h.01M15 12h.01M9 18h.01M15 18h.01",
        // Disposition : une fenêtre découpée en blocs (MLG-563).
        "layout" => "M4 4h16v16H4zm0 5h16M9 9v11",
        "settings" => {
            "M12 4v3m0 10v3m8-8h-3M7 12H4m2-6 2 2m8 8 2 2m-12 0 2-2m8-8 2-2m-2 4a4 4 0 1 1-8 0 4 4 0 0 1 8 0z"
        }
        _ => "M5 12h14",
    };
    let data = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="{paths}" fill="none" stroke="#ffffff" stroke-width="1.65" stroke-linecap="round" stroke-linejoin="round"/></svg>"##
    );
    svg(svg::Handle::from_memory(data.into_bytes()))
        .width(edge)
        .height(edge)
        .style(move |_, _| svg::Style { color: Some(color) })
        .into()
}

fn tag_color(value: &str, fallback: Color) -> Color {
    value
        .strip_prefix('#')
        .filter(|hex| hex.len() == 6)
        .and_then(|hex| u32::from_str_radix(hex, 16).ok())
        .map_or(fallback, |hex| {
            Color::from_rgb8((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
        })
}
