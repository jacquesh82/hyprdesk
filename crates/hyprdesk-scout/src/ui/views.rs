//! Vues du dossier : grille, liste, colonnes, galerie, éléments et pied.

use super::*;
use crate::columns::{Column, ListColumns};
use crate::zoom::ROW_DEFAULT;
use iced::widget::column;

/// Retrait des lignes de la liste à droite et à gauche, ensemble : marge de
/// la liste, de l'élément, et du détail à droite. Ce qui reste est le nom
/// et les colonnes.
const LIST_INSET: f32 = 2. * LIST_PADDING.0 + 2. * 3. + 8.;

/// Retrait du texte dans un titre de colonne (marge d'un bouton) : les
/// valeurs s'y alignent.
const TITLE_INSET: f32 = 8.;

impl<'a> Ui<'a> {
    pub(super) fn pane_header(
        self,
        browser: &'a Browser,
        pane_index: usize,
        tab: &'a Tab,
    ) -> El<'a> {
        let pane = &browser.panes[pane_index];
        let label = location_label(tab.place(), &self.app.roots.home, self.lang);
        let control = self.button(
            self.heading(label).wrapping(text::Wrapping::None),
            Some(Action::Tab(TabAction::Pane(pane_index))),
            browser.panes.len() == 2 && browser.active == pane_index,
        );
        let mut header = row![control, Space::new().width(Fill)];
        if matches!(tab.place(), Place::Trash) {
            header = header.push(self.button(
                self.body(self.tr_label("Empty Trash")),
                (!self.app.emptying_trash()).then_some(Action::File(FileAction::EmptyTrash)),
                false,
            ));
        }
        // L'index a répondu, le disque est encore parcouru.
        if matches!(tab.place(), Place::Search { .. })
            && tab.slot().cancel.is_some()
            && !tab.slot().entries.is_empty()
        {
            header = header.push(crate::searching::dots(self.searching_colors()));
        }
        let header = header
            .push(self.caption(match tab.place() {
                Place::Search {
                    backend: SearchBackend::Indexed,
                    ..
                } if !tab.slot().live => self.tr_label("Hyprdesk index"),
                Place::Search { .. } => self.tr_label("Direct search"),
                _ => self.lang.mode(tab.mode),
            }))
            .align_y(Alignment::Center)
            .spacing(6)
            .padding([6, 10])
            .height(43.);
        if pane.tabs.len() == 1 && browser.panes.len() == 1 {
            return header.into();
        }
        let mut tabs = row![].spacing(4).align_y(Alignment::Center);
        for (index, item) in pane.tabs.iter().enumerate() {
            let label = location_label(item.place(), &self.app.roots.home, self.lang);
            let action = if browser.active == pane_index {
                Action::Tab(TabAction::Tab(index))
            } else {
                Action::Tab(TabAction::Pane(pane_index))
            };
            let target = self.button(
                one_line(label, self.size() - 1.).width(115),
                Some(action),
                index == pane.active,
            );
            let target =
                mouse_area(target).on_right_press(self.act(if browser.active == pane_index {
                    Action::Tab(TabAction::TabMenu(index))
                } else {
                    Action::Tab(TabAction::Pane(pane_index))
                }));
            let close = if browser.active == pane_index {
                Action::Tab(TabAction::CloseTab(index))
            } else {
                Action::Tab(TabAction::Pane(pane_index))
            };
            tabs = tabs.push(
                row![target, self.glyph("close", Some(close), "Close tab", false)]
                    .align_y(Alignment::Center),
            );
        }
        column![
            // Barre de défilement fine, sous les onglets et non par-dessus.
            container(
                scrollable(tabs).direction(scrollable::Direction::Horizontal(
                    scrollable::Scrollbar::new()
                        .width(3)
                        .scroller_width(3)
                        .spacing(3),
                )),
            )
            .padding([3, 7])
            .width(Fill),
            self.rule(),
            header,
        ]
        .into()
    }

    pub(super) fn content(self, tab: &'a Tab) -> El<'a> {
        match tab.mode {
            Mode::Icons => self.grid(tab),
            Mode::List => self.list(tab, 0, false),
            Mode::Columns if matches!(tab.place(), Place::Local(_)) => self.columns(tab),
            Mode::Columns => self.list(tab, 0, false),
            Mode::Gallery => self.gallery(tab),
        }
    }

    fn searching_colors(self) -> crate::searching::Colors {
        crate::searching::Colors {
            ink: self.design.ink,
            accent: self.design.accent,
        }
    }

    pub(super) fn slot_hint(self, slot: &Slot, filtered: bool) -> Option<El<'a>> {
        if slot.error.is_none()
            && slot.entries.is_empty()
            && slot.cancel.is_some()
            && matches!(slot.place, Place::Search { .. })
        {
            let hint = column![
                crate::searching::lens(self.searching_colors()),
                self.caption(self.tr_label("Searching…")),
            ]
            .spacing(14)
            .align_x(Alignment::Center);
            return Some(
                container(hint)
                    .center_x(Fill)
                    .center_y(Fill)
                    .padding(18)
                    .into(),
            );
        }
        let value = if let Some(error) = &slot.error {
            error.clone()
        } else if slot.entries.is_empty() && slot.cancel.is_some() {
            self.tr_label("Loading…").into()
        } else if slot.entries.is_empty() && filtered {
            self.tr_label("No items of this type").into()
        } else if slot.entries.is_empty() {
            self.tr_label(match slot.place {
                Place::Trash => "No items in the trash",
                Place::Recent => "No recent files",
                Place::Search { .. } if slot.partial => {
                    "No results in the folders that could be read"
                }
                Place::Search { .. } => "No results",
                Place::Local(_) => "This folder is empty",
            })
            .into()
        } else {
            return None;
        };
        Some(
            container(self.caption(value).align_x(alignment::Horizontal::Center))
                .center_x(Fill)
                .center_y(Fill)
                .padding(18)
                .into(),
        )
    }

    pub(super) fn vscroll(self, body: impl Into<El<'a>>, tab: &'a Tab, index: usize) -> El<'a> {
        let slot = &tab.slots[index];
        let id = self.id;
        let tab = tab.id;
        let offset = slot.scroll.offset;
        let generation = slot.generation;
        let scroller = scrollable(body)
            .width(Fill)
            .height(Fill)
            .id(scroll_id(tab, index, slot.generation))
            .on_scroll(move |vp| Message::Scroll {
                window: id,
                tab,
                slot: index,
                generation,
                offset: vp.absolute_offset().y,
                size: vp.bounds().size(),
            });
        let scroller = sensor(scroller)
            .on_show(move |size| Message::Scroll {
                window: id,
                tab,
                slot: index,
                generation,
                offset,
                size,
            })
            .on_resize(move |size| Message::Scroll {
                window: id,
                tab,
                slot: index,
                generation,
                offset,
                size,
            });
        widget::keyed_column([(generation, scroller.into())])
            .width(Fill)
            .height(Fill)
            .into()
    }

    /// Fond restant sous les éléments, jusqu'au bas de la vue : le lasso
    /// doit pouvoir partir de là.
    pub(super) fn filler(self, slot: &Slot, used: f32) -> Space {
        Space::new().height((slot.scroll.height - used).max(0.))
    }

    /// Rectangle de sélection sur le contenu défilant d'une vue.
    pub(super) fn lasso(self, body: impl Into<El<'a>>, tab: &'a Tab, slot: usize) -> El<'a> {
        let id = self.id;
        let tab = tab.id;
        crate::lasso::lasso(body, move |area, done| {
            Message::Act(
                id,
                Action::Pick(PickAction::Lasso {
                    tab,
                    slot,
                    area,
                    done,
                }),
            )
        })
        .on_click(self.act(Action::Pick(PickAction::BackgroundClick(tab))))
        .color(self.design.accent)
        .into()
    }

    pub(super) fn grid(self, tab: &'a Tab) -> El<'a> {
        let slot = tab.slot();
        if let Some(hint) = self.slot_hint(slot, tab.filter.is_some()) {
            return hint;
        }
        let edge = self.app.sizes(tab).0;
        let pitch = grid_pitch(edge, self.size());
        let columns = grid_columns(slot.scroll.width, edge);
        // Le nom, raccourci à la largeur de sa case.
        let cell = (slot.scroll.width - 2. * GRID_PADDING.0) / columns as f32;
        let letters = ((cell - 14.) / (self.size() * 0.54)).max(8.) as usize;
        let total = slot.entries.len().div_ceil(columns);
        let range = visible(
            total,
            pitch,
            slot.scroll.offset,
            slot.scroll.height.max(300.),
        );
        let mut rows = column![Space::new().height(range.start as f32 * pitch)].width(Fill);
        for y in range.clone() {
            let mut line = row![].width(Fill);
            for x in 0..columns {
                let index = y * columns + x;
                if let Some(entry) = slot.entries.get(index) {
                    let thumb = self.thumbnail(entry, Mode::Icons, edge);
                    let title = short(&entry.label, letters);
                    let title = self
                        .body(title)
                        .size(self.size())
                        .align_x(alignment::Horizontal::Center)
                        .wrapping(text::Wrapping::None);
                    let body =
                        container(column![thumb, title].spacing(6).align_x(Alignment::Center))
                            .padding([6, 8]);
                    line = line.push(
                        self.item(tab, 0, index, body, None, true)
                            .width(Fill)
                            .height(pitch),
                    );
                } else {
                    line = line.push(Space::new().width(Fill));
                }
            }
            rows = rows.push(line.height(pitch));
        }
        rows = rows.push(Space::new().height((total - range.end) as f32 * pitch));
        let (x, y) = GRID_PADDING;
        let used = total as f32 * pitch + 2. * y;
        let body = container(rows.push(self.filler(slot, used)))
            .width(Fill)
            .padding([y, x]);
        self.vscroll(self.lasso(body, tab, 0), tab, 0)
    }

    pub(super) fn list(self, tab: &'a Tab, index: usize, compact: bool) -> El<'a> {
        let slot = &tab.slots[index];
        if let Some(hint) = self.slot_hint(slot, tab.filter.is_some()) {
            return hint;
        }
        let edge = self.app.sizes(tab).1;
        let pitch = list_pitch(edge, self.size());
        let thumbnails = tab.mode == Mode::List && edge >= ROW_THUMBNAILS;
        let range = visible(
            slot.entries.len(),
            pitch,
            slot.scroll.offset,
            slot.scroll.height.max(300.),
        );
        let mut rows = column![Space::new().height(range.start as f32 * pitch)].width(Fill);
        // Colonnes de détail choisies (MLG-577), repliées faute de place.
        let shown = if compact {
            Vec::new()
        } else {
            self.app
                .settings
                .list_columns
                .shown(slot.scroll.width - LIST_INSET, slot.place.scattered())
        };
        let details = !shown.is_empty();
        for i in range.clone() {
            let entry = &slot.entries[i];
            let icon = if thumbnails {
                self.thumbnail(entry, Mode::List, edge)
            } else {
                self.file_icon(Some(entry), edge)
            };
            let title = row![
                icon,
                self.filename(&entry.label),
                if entry.link {
                    self.caption("↗")
                } else {
                    self.caption("")
                },
            ]
            .spacing(8)
            .align_y(Alignment::Center)
            .width(Fill);
            // Le nom saisit l'élément ; les colonnes de détail sont du fond,
            // d'où part le lasso.
            let mut name = row![title]
                .width(Fill)
                .spacing(8)
                .align_y(Alignment::Center);
            if compact && entry.is_dir() {
                name = name.push(glyph("chevron", 12., self.design.muted));
            }
            let mut fields = row![].align_y(Alignment::Center);
            for &(column, width) in &shown {
                fields = fields.push(self.cell(entry, column, width));
            }
            let hit = container(name)
                .padding([0, 8])
                .center_y(pitch - 2.)
                .width(Fill);
            let rest = details.then(|| {
                container(fields)
                    .padding(iced::Padding {
                        right: 8.,
                        ..iced::Padding::ZERO
                    })
                    .center_y(pitch - 2.)
                    .into()
            });
            rows = rows.push(
                self.item(tab, index, i, hit, rest, false)
                    .width(Fill)
                    .height(pitch),
            );
        }
        rows = rows.push(Space::new().height((slot.entries.len() - range.end) as f32 * pitch));
        let (x, y) = LIST_PADDING;
        let used = slot.entries.len() as f32 * pitch + 2. * y;
        let body = container(rows.push(self.filler(slot, used)))
            .width(Fill)
            .padding([y, x]);
        let scroller = self.vscroll(self.lasso(body, tab, index), tab, index);
        if compact {
            return scroller;
        }
        let mut header = row![self.sort_control(tab, Sort::Name).width(Fill)];
        for &(column, width) in &shown {
            header = header.push(self.column_handle(column)).push(
                container(self.column_title(tab, column))
                    .width(width)
                    .clip(true),
            );
        }
        // Les en-têtes s'alignent sur les cellules : même retrait à droite
        // que les lignes (marge de la liste, de l'élément, du détail).
        let header = header
            .padding(iced::Padding {
                top: 3.,
                bottom: 3.,
                left: 10.,
                right: LIST_INSET - LIST_PADDING.0 - 3.,
            })
            .align_y(Alignment::Center);
        // Clic droit sur l'en-tête : les colonnes à montrer.
        let header =
            mouse_area(header).on_right_press(self.act(Action::Tab(TabAction::ColumnsMenu)));
        column![header, self.rule(), scroller].height(Fill).into()
    }

    /// Cellule d'une colonne de détail : l'écart qui la précède compris,
    /// pour tomber sous son en-tête (poignée, puis titre).
    fn cell(self, entry: &'a Entry, column: Column, width: f32) -> El<'a> {
        if column == Column::Location {
            return self.location_cell(entry, width);
        }
        let value: Cow<'a, str> = match column {
            Column::Location => unreachable!("drawn by location_cell"),
            Column::Size if entry.is_dir() => "—".into(),
            Column::Size => byte_size(entry.size).into(),
            Column::Type => self.lang.kind(entry.kind).into(),
            Column::Modified => date(entry.modified).into(),
            Column::Permissions => crate::columns::permissions(entry).into(),
            Column::Owner => crate::columns::owner(entry.uid).into(),
        };
        container(self.caption(value).wrapping(text::Wrapping::None))
            .padding(iced::Padding {
                left: ListColumns::GAP + TITLE_INSET,
                ..iced::Padding::ZERO
            })
            .width(ListColumns::GAP + width)
            .clip(true)
            .into()
    }

    /// Le dossier de l'élément : trop long, il perd son début, car c'est la
    /// fin qui distingue deux résultats ; en entier dans l'infobulle.
    fn location_cell(self, entry: &'a Entry, width: f32) -> El<'a> {
        let folder = crate::columns::location(entry, &self.app.roots.home);
        let label = Element::new(
            Filename::new(
                folder.clone(),
                self.design.typography.body,
                self.design.typography.caption_size,
                self.design.muted,
            )
            .keep_end(),
        );
        container(self.full_text(label, folder))
            .padding(iced::Padding {
                left: ListColumns::GAP + TITLE_INSET,
                ..iced::Padding::ZERO
            })
            .width(ListColumns::GAP + width)
            .clip(true)
            .into()
    }

    /// Titre d'une colonne : il trie si la colonne a un tri.
    fn column_title(self, tab: &Tab, column: Column) -> El<'a> {
        match column.sort() {
            Some(sort) => self.sort_control(tab, sort).width(Fill).into(),
            None => container(
                self.caption(self.tr_label(column.label()))
                    .wrapping(text::Wrapping::None),
            )
            .padding([5., TITLE_INSET])
            .into(),
        }
    }

    /// Poignée avant une colonne de détail : la glisser change sa largeur,
    /// un double-clic la remet d'origine (MLG-577).
    fn column_handle(self, column: Column) -> El<'a> {
        let grabbed = self
            .app
            .browsers
            .get(&self.id)
            .and_then(|browser| browser.column_grab)
            .is_some_and(|grab| grab.column == column);
        let line = if grabbed {
            self.design.accent
        } else {
            self.design.line
        };
        let bar = container(Space::new().width(1).height(16)).style(move |_| container::Style {
            background: Some(line.into()),
            ..Default::default()
        });
        let handle = container(bar).center_x(ListColumns::GAP).center_y(26);
        mouse_area(handle)
            .on_press(self.act(Action::Tab(TabAction::ColumnGrab(column))))
            .on_double_click(self.act(Action::Tab(TabAction::ColumnWidthReset(column))))
            .interaction(iced::mouse::Interaction::ResizingHorizontally)
            .into()
    }

    pub(super) fn filename(self, name: &'a str) -> El<'a> {
        self.ellipsized(name, name)
    }

    pub(super) fn ellipsized(self, label: impl Into<Cow<'a, str>>, hint: &'a str) -> El<'a> {
        let label = Element::new(Filename::new(
            label,
            self.design.typography.body,
            self.size(),
            self.design.ink,
        ));
        self.full_text(label, hint)
    }

    /// Le texte entier dans une infobulle, pour un texte qui se coupe.
    fn full_text(self, label: El<'a>, hint: impl Into<Cow<'a, str>>) -> El<'a> {
        tooltip(
            label,
            self.panel(
                self.body(hint.into()).wrapping(text::Wrapping::WordOrGlyph),
                self.design.raised,
                7.,
            )
            .max_width(460)
            .padding([5, 8]),
            tooltip::Position::FollowCursor,
        )
        .delay(std::time::Duration::from_millis(750))
        .padding(0)
        .into()
    }

    pub(super) fn sort_control(self, tab: &Tab, sort: Sort) -> widget::Button<'a, Message> {
        let label = self.lang.sort(sort);
        let title = if tab.sort == sort {
            format!("{label} {}", if tab.descending { "↓" } else { "↑" })
        } else {
            label.into()
        };
        self.button(
            self.caption(title),
            Some(Action::Tab(TabAction::Sort(sort))),
            false,
        )
    }

    pub(super) fn columns(self, tab: &'a Tab) -> El<'a> {
        let mut line = row![].height(Fill).spacing(5);
        for (index, slot) in tab.slots.iter().enumerate() {
            let name = location_label(&slot.place, &self.app.roots.home, self.lang);
            let header = container(self.caption(name).wrapping(text::Wrapping::None))
                .padding([7, 11])
                .width(Fill)
                .clip(true);
            let item = column![header, self.rule(), self.list(tab, index, true)].height(Fill);
            line = line.push(
                self.panel(
                    item,
                    if index == tab.active {
                        self.design.surface
                    } else {
                        self.design.background
                    },
                    7.,
                )
                .width(208. + (self.app.sizes(tab).1 - ROW_DEFAULT).max(0.))
                .height(Fill)
                .clip(true),
            );
        }
        if let Some(entry) = tab.slot().current().filter(|entry| !entry.is_dir()) {
            line = line.push(
                self.panel(
                    column![
                        container(one_line(entry.label.as_str(), self.size()))
                            .padding([7, 8])
                            .width(Fill)
                            .clip(true),
                        self.rule(),
                        self.preview(tab, None, 0),
                    ]
                    .height(Fill),
                    self.design.background,
                    7.,
                )
                .width(255)
                .height(Fill)
                .clip(true),
            );
        }
        scrollable(container(line).padding(6))
            .horizontal()
            .id(column_scroll_id(tab.id))
            .width(Fill)
            .height(Fill)
            .into()
    }

    pub(super) fn gallery(self, tab: &'a Tab) -> El<'a> {
        let slot = tab.slot();
        if let Some(hint) = self.slot_hint(slot, tab.filter.is_some()) {
            return hint;
        }
        let width = tab.film_scroll.width.max(360.);
        let range = visible(
            slot.entries.len(),
            FILM_PITCH,
            tab.film_scroll.offset,
            width,
        );
        let mut film = row![Space::new().width(range.start as f32 * FILM_PITCH)].height(101);
        for index in range.clone() {
            let item = &slot.entries[index];
            let inner = column![
                self.thumbnail(item, Mode::Gallery, 47.),
                self.caption(short(&item.label, 14))
                    .wrapping(text::Wrapping::None),
            ]
            .spacing(5)
            .align_x(Alignment::Center);
            film = film.push(
                self.item(
                    tab,
                    0,
                    index,
                    container(inner).center_x(Fill).center_y(92.),
                    None,
                    false,
                )
                .width(FILM_PITCH)
                .height(98.),
            );
        }
        film = film.push(Space::new().width((slot.entries.len() - range.end) as f32 * FILM_PITCH));
        let id = self.id;
        let tab_id = tab.id;
        let offset = tab.film_scroll.offset;
        let generation = slot.generation;
        let scroller = scrollable(film)
            .horizontal()
            .id(film_id(tab_id))
            .width(Fill)
            .height(105)
            .on_scroll(move |view| Message::Film {
                window: id,
                tab: tab_id,
                generation,
                offset: view.absolute_offset().x,
                width: view.bounds().width,
            });
        let scroller = sensor(scroller)
            .on_show(move |size| Message::Film {
                window: id,
                tab: tab_id,
                generation,
                offset,
                width: size.width,
            })
            .on_resize(move |size| Message::Film {
                window: id,
                tab: tab_id,
                generation,
                offset,
                width: size.width,
            });
        let scroller = widget::keyed_column([(generation, scroller.into())]).width(Fill);
        column![
            container(self.preview(tab, Some(&tab.magnifier), 0))
                .width(Fill)
                .height(Fill)
                .padding(12),
            row![
                self.control(
                    "Previous item",
                    Action::Pick(PickAction::MoveCursor(-1, false))
                ),
                Space::new().width(Fill),
                self.control("Quick Look", Action::Peek(PeekAction::QuickLook)),
                self.control("Next item", Action::Pick(PickAction::MoveCursor(1, false))),
            ]
            .padding([2, 8]),
            self.rule(),
            scroller,
        ]
        .height(Fill)
        .into()
    }

    /// Étiquette qui suit le pointeur pendant un glissé : combien
    /// d'éléments, et vers quel dossier.
    pub(super) fn drag_chip(self, drag: &'a crate::browser::Drag) -> El<'a> {
        let count = drag.paths.len();
        let what = if count == 1 {
            drag.paths
                .first()
                .map_or_else(String::new, |path| display_name(path))
        } else {
            format!("{count} {}", self.tr_label("items"))
        };
        let label = match &drag.target {
            Some(target) => format!("{what} → {}", display_name(target)),
            None => what,
        };
        let chip = self
            .panel(
                row![
                    glyph(
                        if count == 1 { "file" } else { "folder" },
                        15.,
                        self.design.accent
                    ),
                    self.body(short(&label, 48)).wrapping(text::Wrapping::None),
                ]
                .spacing(7)
                .align_y(Alignment::Center),
                self.design.raised,
                8.,
            )
            .padding([5, 10]);
        container(chip)
            .padding(iced::Padding {
                left: drag.at.x + 16.,
                top: drag.at.y + 14.,
                ..iced::Padding::ZERO
            })
            .width(Fill)
            .height(Fill)
            .into()
    }

    /// Glissé en cours dans cette fenêtre (le pointeur a bougé).
    pub(super) fn dragging(self) -> Option<&'a crate::browser::Drag> {
        self.app
            .browsers
            .get(&self.id)
            .and_then(|browser| browser.drag.as_ref())
            .filter(|drag| drag.active)
    }

    /// Un élément de la vue. `hit` le saisit (clic, double clic, menu,
    /// glisser-déposer) ; `rest` complète la ligne sans le saisir : le lasso
    /// part de là (colonnes de la liste). `tight` serre la carte autour de
    /// son contenu (grille) : l'espace entre les icônes est du fond.
    pub(super) fn item(
        self,
        tab: &'a Tab,
        slot: usize,
        index: usize,
        hit: impl Into<El<'a>>,
        rest: Option<El<'a>>,
        tight: bool,
    ) -> widget::Container<'a, Message> {
        let item = &tab.slots[slot].entries[index];
        let selected = tab.slots[slot].selected.contains(&item.path);
        let event = |open, menu| {
            self.act(Action::Pick(PickAction::Entry {
                tab: tab.id,
                slot,
                index,
                path: item.path.clone(),
                open,
                menu,
            }))
        };
        let mut tile = mouse_area(hit.into())
            .on_press(event(false, false))
            .on_double_click(event(true, false))
            .on_right_press(event(false, true))
            .interaction(iced::mouse::Interaction::Pointer);
        // Un dossier reçoit ce qu'on y dépose.
        let dragging = self.dragging();
        let target = dragging.and_then(|drag| drag.target.as_ref()) == Some(&item.path);
        if dragging.is_some() && item.is_dir() && matches!(tab.slots[slot].place, Place::Local(_)) {
            tile = tile
                .on_release(self.act(Action::File(FileAction::DropOn(item.path.clone()))))
                .on_enter(self.act(Action::File(FileAction::DropHover(item.path.clone()))))
                .on_exit(self.act(Action::File(FileAction::DropLeave(item.path.clone()))));
        }
        let content: El<'a> = match rest {
            Some(rest) => row![tile, rest].align_y(Alignment::Center).into(),
            None => tile.into(),
        };
        let d = self.design;
        let mut card = container(content)
            .clip(true)
            .style(move |_| container::Style {
                background: if target {
                    Some(mix(d.selection, d.accent, 0.3).into())
                } else {
                    selected.then_some(d.selection.into())
                },
                border: Border {
                    radius: 7.0.into(),
                    color: if target {
                        d.accent
                    } else if selected {
                        mix(d.line, d.accent, 0.55)
                    } else {
                        Color::TRANSPARENT
                    },
                    width: if target { 2. } else { 1. },
                },
                ..Default::default()
            });
        if !tight {
            card = card.width(Fill).height(Fill);
        }
        let outer = container(card).padding([1, 3]);
        if tight {
            outer.center_x(Fill).center_y(Fill)
        } else {
            outer
        }
    }

    pub(super) fn file_icon(self, entry: Option<&Entry>, edge: f32) -> El<'a> {
        // Même icône que le bureau hyprdesk pour le même type (MLG-515).
        let found = match entry {
            Some(entry) => self.app.desktop.entry_icon(entry),
            None => self.app.desktop.icon(crate::desktop::QUICK_LOOK_ID),
        };
        if let Some(handle) = found {
            return widget::image(handle.clone())
                .width(edge)
                .height(edge)
                .content_fit(ContentFit::Contain)
                .into();
        }
        // Rien dans le design ni le thème : l'image intégrée, la même que
        // sur le bureau (hyprdesk_files::icons::bundled).
        match entry {
            Some(entry) if entry.kind != Kind::Special => svg(svg::Handle::from_memory(
                hyprdesk_files::icons::bundled(&entry.path, entry.is_dir()),
            ))
            .width(edge)
            .height(edge)
            .into(),
            _ => file_icon(entry.map_or(Kind::File, |entry| entry.kind), edge),
        }
    }

    pub(super) fn framed(self, handle: &widget::image::Handle, edge: f32) -> El<'a> {
        self.panel(
            widget::image(handle.clone())
                .width(edge)
                .height(edge)
                .content_fit(ContentFit::Contain),
            self.design.background,
            6.,
        )
        .width(edge)
        .height(edge)
        .clip(true)
        .into()
    }

    /// La vignette de Get Info : l'aperçu de l'élément courant s'il est là
    /// (celui du Coup d'œil, chargé quelle que soit la vue), sinon celle de
    /// la grille, que seules les vues Icônes et Galerie produisent.
    pub(super) fn inspector_art(self, tab: &'a Tab, entry: &Entry, edge: f32) -> El<'a> {
        let image = match &tab.preview {
            Some((path, Ok(preview))) if *path == entry.path => match preview {
                Preview::Image { handle, .. } | Preview::Document { handle, .. } => Some(handle),
                Preview::Animation { frames, .. } => Some(frames.current()),
                Preview::Web {
                    image: Some((handle, _)),
                    ..
                }
                | Preview::Media {
                    image: Some((handle, _)),
                    ..
                } => Some(handle),
                _ => None,
            },
            _ => None,
        };
        match image {
            Some(handle) => self.framed(handle, edge),
            None => self.thumbnail(entry, Mode::Icons, edge),
        }
    }

    pub(super) fn thumbnail(self, entry: &Entry, mode: Mode, edge: f32) -> El<'a> {
        let side = thumb_edge(mode, edge);
        // L'autre taille en attendant : le zoom ne repasse pas par l'icône.
        let other = if side == THUMB_LARGE {
            THUMB_SMALL
        } else {
            THUMB_LARGE
        };
        let image = [side, other]
            .into_iter()
            .find_map(|side| self.app.thumbnails.get(&preview::Key::new(entry, side)));
        if let Some(handle) = image {
            self.framed(handle, edge)
        } else {
            let art = self.file_icon(Some(entry), edge);
            if entry.link {
                stack![
                    art,
                    container(self.caption("↗"))
                        .align_right(Fill)
                        .align_bottom(Fill)
                ]
                .width(edge)
                .height(edge)
                .into()
            } else {
                art
            }
        }
    }

    pub(super) fn footer(self, browser: &'a Browser) -> El<'a> {
        let tab = browser.tab();
        let mut crumbs = row![].align_y(Alignment::Center).spacing(1);
        if let Some(path) = tab.place().root() {
            let mut ancestors: Vec<_> = path.ancestors().collect();
            ancestors.reverse();
            for (position, path) in ancestors.iter().enumerate() {
                if position > 0 {
                    crumbs = crumbs.push(glyph("chevron", 11., self.design.muted));
                }
                let label = if *path == self.app.roots.home {
                    self.tr_label("Home").into()
                } else {
                    display_name(path)
                };
                crumbs = crumbs.push(self.button(
                    self.caption(label).wrapping(text::Wrapping::None),
                    Some(Action::Nav(NavAction::Navigate(Route::Local(
                        path.to_path_buf(),
                    )))),
                    false,
                ));
            }
        } else if matches!(tab.place(), Place::Recent) {
            crumbs = crumbs
                .push(self.control("Recent", Action::Nav(NavAction::Navigate(Route::Recent))));
        } else {
            crumbs =
                crumbs.push(self.control("Trash", Action::Nav(NavAction::Navigate(Route::Trash))));
        }
        let path = row![
            self.glyph(
                "path",
                Some(Action::Nav(NavAction::EditPath)),
                "Edit path",
                browser.path_input.is_some()
            ),
            // Barre de défilement fine, sous le chemin et non par-dessus
            // (elle le masquait, MLG-604) ; calé à droite, sur le dossier le plus
            // profond.
            scrollable(crumbs)
                .direction(scrollable::Direction::Horizontal(
                    scrollable::Scrollbar::new()
                        .width(3)
                        .scroller_width(3)
                        .spacing(3),
                ))
                .anchor_right()
                .width(Fill),
        ]
        .push(self.job_strip())
        .spacing(7)
        .align_y(Alignment::Center);
        self.panel(path, self.design.background, 9.)
            .padding([2, 6])
            .width(Fill)
            .into()
    }

    /// Barre d'état : la ligne d'état, bloc à part de la barre de chemin
    /// pour se placer seule (MLG-591).
    pub(super) fn status_bar(self, browser: &'a Browser) -> El<'a> {
        self.panel(self.status_line(browser), self.design.background, 9.)
            .padding([2, 6])
            .width(Fill)
            .into()
    }

    /// Ligne d'état (MLG-585) : à gauche le contenu du dossier, ou ce qui
    /// se passe (chargement, message) ; la sélection et sa taille ; à
    /// droite les fichiers cachés, le tri et la place libre du volume.
    fn status_line(self, browser: &'a Browser) -> El<'a> {
        let d = self.design;
        let tab = browser.tab();
        let slot = tab.slot();
        let lang = self.lang;
        let count = |n: usize, one: &'static str, many: &'static str| {
            format!("{n} {}", self.tr_label(if n == 1 { one } else { many }))
        };
        let summary = crate::status::summary(&slot.entries, &slot.selected);
        let state = if let Some(status) = &browser.status {
            status.clone()
        } else if slot.cancel.is_some() {
            self.tr_label(match slot.place {
                Place::Search { .. } => "Searching…",
                _ => "Loading…",
            })
            .into()
        } else {
            let mut parts = vec![
                count(summary.folders, "folder", "folders"),
                count(summary.files, "file", "files"),
            ];
            if slot.partial {
                parts.insert(0, self.tr_label("Partial results").into());
            }
            parts.join(" · ")
        };
        let narrow = browser.size.width < 900.;
        let mut line = row![
            self.caption(short(&state, if narrow { 40 } else { 80 }))
                .wrapping(text::Wrapping::None)
        ]
        .spacing(12)
        .align_y(Alignment::Center);
        if summary.selected > 0 {
            let mut chosen = format!("{} {}", summary.selected, lang.selected(summary.selected));
            if summary.selected > summary.selected_folders {
                chosen = format!("{chosen} · {}", byte_size(summary.selected_size));
            }
            line = line.push(
                self.caption(chosen)
                    .color(d.accent)
                    .wrapping(text::Wrapping::None),
            );
        }
        line = line.push(Space::new().width(Fill));
        let small = |label: String, action: Action| {
            self.button(
                self.caption(label).wrapping(text::Wrapping::None),
                Some(action),
                false,
            )
            .padding([0, 6])
        };
        if !narrow {
            line = line.push(small(
                self.tr_label(if self.app.settings.show_hidden {
                    "Hidden files shown"
                } else {
                    "Hidden files hidden"
                })
                .into(),
                Action::Nav(NavAction::Hidden),
            ));
            let arrow = if tab.descending { "↓" } else { "↑" };
            line = line.push(small(
                format!("{} {arrow}", lang.sort(tab.sort)),
                Action::Tab(TabAction::Sort(tab.sort)),
            ));
        }
        // Le filtre par type se voit toujours, même étroit : un clic le retire.
        if let Some(kind) = tab.filter {
            line = line.push(tooltip(
                self.button(
                    self.caption(format!("{} ✕", lang.kind_filter(kind)))
                        .color(d.accent)
                        .wrapping(text::Wrapping::None),
                    Some(Action::Tab(TabAction::Filter(None))),
                    false,
                )
                .padding([0, 6]),
                self.panel(
                    self.body(self.tr_label("Clear type filter")).size(12),
                    d.raised,
                    7.,
                )
                .padding([5, 8]),
                tooltip::Position::Top,
            ));
        }
        if let Some((_, free, total)) = tab
            .free_space
            .as_ref()
            .filter(|(path, _, _)| tab.place().root() == Some(path.as_path()))
        {
            let used = 1. - *free as f32 / (*total).max(1) as f32;
            let color = if used > 0.9 { d.danger } else { d.accent };
            let track = mix(d.surface, d.ink, 0.15);
            line = line.push(
                row![
                    self.caption(format!(
                        "{} {} {}",
                        byte_size(*free),
                        self.tr_label("free of"),
                        byte_size(*total)
                    ))
                    .wrapping(text::Wrapping::None),
                    widget::progress_bar(0.0..=1.0, used)
                        .girth(4)
                        .length(54)
                        .style(move |_| widget::progress_bar::Style {
                            background: iced::Background::Color(track),
                            bar: iced::Background::Color(color),
                            border: Border {
                                radius: 2.0.into(),
                                ..Default::default()
                            },
                        }),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
            );
        }
        line = line.push(self.zoom_control(browser));
        container(line).padding([2, 4]).into()
    }

    /// Zoom de la vue active, au bout de la barre d'état : réduire, curseur,
    /// agrandir, et le pourcentage, qui rend la taille d'origine.
    fn zoom_control(self, browser: &'a Browser) -> El<'a> {
        let d = self.design;
        let tab = browser.tab();
        let scale = Scale::of(tab.mode);
        let (icon, row) = self.app.sizes(tab);
        let value = match scale {
            Scale::Icon => icon,
            Scale::Row => row,
            // Rien à agrandir : pas de réglage.
            Scale::Picture if !tab.magnifies() => return Space::new().into(),
            Scale::Picture => tab.magnifier.zoom,
        };
        let range = scale.range();
        let zoom = |zoom| Action::Tab(TabAction::Zoom(None, zoom));
        let step = |name, label, command, count, possible: bool| {
            let color = if possible { d.ink } else { d.muted };
            self.tipped(
                self.button(
                    glyph(name, 13., color),
                    possible.then(|| zoom(Zoom::Step(count))),
                    false,
                )
                .padding([2, 4]),
                self.hinted(label, command),
            )
        };
        let mut line = row![step(
            "minus",
            "Zoom out",
            Command::ZoomOut,
            -1,
            value > *range.start()
        )]
        .spacing(3)
        .align_y(Alignment::Center);
        if browser.size.width >= 760. {
            line = line.push(
                slider(range.clone(), value, move |value| {
                    self.act(zoom(Zoom::Set(value)))
                })
                .step(if scale == Scale::Picture { 0.05 } else { 1_f32 })
                .width(90)
                .height(14),
            );
        }
        let percent = format!("{:.0} %", value / scale.default() * 100.);
        line.push(step(
            "plus",
            "Zoom in",
            Command::ZoomIn,
            1,
            value < *range.end(),
        ))
        .push(
            self.tipped(
                self.button(
                    self.caption(percent)
                        .wrapping(text::Wrapping::None)
                        .align_x(alignment::Horizontal::Right)
                        .width(42),
                    Some(zoom(Zoom::Reset)),
                    false,
                )
                .padding([0, 4]),
                self.hinted("Reset zoom", Command::ZoomReset),
            ),
        )
        .into()
    }

    /// Un bouton de la barre d'état et sa bulle, au-dessus de lui.
    fn tipped(self, button: widget::Button<'a, Message>, hint: &'static str) -> El<'a> {
        tooltip(
            button,
            self.panel(
                self.body(self.tr_label(hint)).size(12),
                self.design.raised,
                7.,
            )
            .padding([5, 8]),
            tooltip::Position::Top,
        )
        .gap(6)
        .into()
    }
}
