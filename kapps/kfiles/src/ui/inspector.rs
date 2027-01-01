//! Inspecteur : aperçu, occupation, image et son.

use super::*;
use iced::widget::column;

impl<'a> Ui<'a> {
    pub(super) fn inspector(self, browser: &'a Browser, full: bool) -> El<'a> {
        let tab = browser.tab();
        let slot = tab.slot();
        // En fenêtre, son titre dit déjà « Informations ».
        let mut fields = column![].spacing(11).width(Fill);
        if !full {
            fields = fields.push(self.heading(self.tr_label("Get Info")));
        }
        if slot.selected.len() > 1 {
            fields = fields.push(self.body(format!(
                "{} {}",
                slot.selected.len(),
                self.tr_label("selected")
            )));
        } else if let Some(entry) = slot.current() {
            if !full {
                fields = fields.push(
                    container(self.inspector_art(tab, entry, 64.))
                        .center_x(Fill)
                        .padding([5, 0]),
                );
            }
            fields = fields
                .push(self.heading(entry.label.as_str()))
                .push(self.rule());
            let path = entry
                .trash
                .as_ref()
                .map_or_else(|| entry.path.clone(), |trash| trash.original_path());
            let properties = [
                ("Type", self.lang.kind(entry.kind).into()),
                ("Size", self.entry_size(tab, entry)),
                ("Modified", date(entry.modified)),
                ("Permissions", format!("{:04o}", entry.mode & 0o7777)),
                ("Owner", format!("UID {} · GID {}", entry.uid, entry.gid)),
            ];
            let mut extra = Vec::new();
            if let Some((
                _,
                Ok(
                    Preview::Image { dimensions, .. }
                    | Preview::Animation { dimensions, .. }
                    | Preview::Document { dimensions, .. },
                ),
            )) = &tab.preview
            {
                extra.push(("Dimensions", format!("{} × {}", dimensions.0, dimensions.1)));
            }
            if let Some((_, Ok(Preview::Link(path)))) = &tab.preview {
                extra.push(("Link target", path.display().to_string()));
            }
            let field = |label, value| {
                column![self.caption(self.tr_label(label)), self.body(value)].spacing(3)
            };
            for (label, value) in properties {
                fields = fields.push(field(label, value));
            }
            // Le chemin, cliquable (MLG-579), entre la fiche et l'aperçu.
            fields = fields.push(
                column![self.caption(self.tr_label("Path")), self.path_links(&path)].spacing(3),
            );
            for (label, value) in extra {
                fields = fields.push(field(label, value));
            }
            // Contenu d'une archive (MLG-592) : son résumé, l'ouvrir.
            if let Some((
                path,
                Ok(Preview::Archive {
                    tree,
                    truncated,
                    locked,
                }),
            )) = &tab.preview
                && path == &entry.path
            {
                fields = fields.push(self.archive_summary(entry, tree, *truncated, *locked));
            }
            if self.app.settings.plugins.checksum && !entry.is_dir() {
                fields = fields.push(self.checksums(tab, entry));
            }
            // La fenêtre Informations range les gestes dans ses onglets
            // (MLG-732) ; seul le panneau latéral garde ses Actions.
            if !full {
                fields = fields.push(self.info_actions(browser));
            }
        } else {
            fields = fields.push(self.caption(self.tr_label("No selection")));
        }
        // Marge à droite : le texte ne passe plus sous la barre de défilement.
        scrollable(container(fields).padding(iced::Padding::ZERO.right(12)))
            .width(Fill)
            .into()
    }

    /// La taille d'un élément ; celle d'un dossier est son contenu entier
    /// quand l'occupation est connue (MLG-732), « … » pendant le calcul.
    fn entry_size(self, tab: &'a Tab, entry: &'a Entry) -> String {
        use crate::occupancy::files;
        if !entry.is_dir() {
            return byte_size(entry.size);
        }
        let state = tab.occupancy.as_ref().filter(|o| o.path == entry.path);
        match state.and_then(|o| o.result.as_ref()) {
            Some(Ok(o)) => {
                let least = if o.complete() {
                    String::new()
                } else {
                    format!("{} ", self.tr_label("at least"))
                };
                format!(
                    "{least}{} · {}",
                    byte_size(o.size),
                    files(self.lang, o.files)
                )
            }
            _ if state.is_some_and(|o| o.busy) => "…".into(),
            _ => "—".into(),
        }
    }

    /// Le chemin des Informations, segment par segment (MLG-579) : un clic
    /// sur un dossier l'ouvre, l'élément suivant du chemin sélectionné ; un
    /// clic sur le nom ouvre le dossier de l'élément, l'élément sélectionné.
    /// Les segments passent à la ligne entre eux.
    pub(super) fn path_links(self, path: &Path) -> El<'a> {
        let d = self.design;
        let mut segments = row![];
        for (label, target) in path_segments(path) {
            segments = segments.push(
                self.link(
                    text(label).size(self.size()).font(d.typography.body),
                    Action::Nav(NavAction::Reveal(target)),
                )
                .padding([1, 0]),
            );
        }
        segments.wrap().into()
    }

    /// Section Actions des Informations (MLG-584) : ce que propose le clic
    /// droit sur l'élément, groupe par groupe, en boutons qui passent à la
    /// ligne ; « Informations » elle-même écartée.
    fn info_actions(self, browser: &'a Browser) -> El<'a> {
        let d = self.design;
        let mut section = column![self.caption(self.tr_label("Actions"))]
            .spacing(6)
            .width(Fill);
        if browser.tab().slot().selected.is_empty() {
            return section
                .push(self.control("Quick Look", Action::Peek(PeekAction::QuickLook)))
                .into();
        }
        for group in self.menu_groups(browser, Menu::Items) {
            let mut line = row![].spacing(4);
            let mut any = false;
            for (label, _, action, tone) in group {
                if matches!(action, Action::Panel(PanelAction::Properties)) {
                    continue;
                }
                let label: Cow<'static, str> = match label {
                    Cow::Borrowed(label) => Cow::Borrowed(self.tr_label(label)),
                    owned => owned,
                };
                any = true;
                line = line.push(
                    self.button(
                        self.menu_label(label, tone).size(self.size() - 1.),
                        Some(action),
                        false,
                    )
                    .padding([4, 8])
                    .style(move |_, status| {
                        let over =
                            matches!(status, button::Status::Hovered | button::Status::Pressed);
                        button::Style {
                            background: fill(if over {
                                mix(d.raised, d.accent, 0.18)
                            } else {
                                d.raised
                            }),
                            text_color: d.ink,
                            border: Border {
                                radius: 7.0.into(),
                                width: 1.,
                                color: d.line,
                            },
                            ..Default::default()
                        }
                    }),
                );
            }
            if any {
                section = section.push(line.wrap().vertical_spacing(4));
            }
        }
        section.into()
    }

    /// Un texte qui se clique comme un lien : accent, fond au survol.
    fn link(self, content: impl Into<El<'a>>, action: Action) -> widget::Button<'a, Message> {
        let d = self.design;
        button(content)
            .on_press(self.act(action))
            .style(move |_, status| {
                let over = matches!(status, button::Status::Hovered | button::Status::Pressed);
                button::Style {
                    background: if over {
                        fill(mix(d.raised, d.accent, 0.18))
                    } else {
                        None
                    },
                    text_color: if over { d.ink } else { d.accent },
                    border: Border {
                        radius: 4.0.into(),
                        ..Default::default()
                    },
                    ..Default::default()
                }
            })
    }

    /// Sommes de contrôle du fichier (MLG-582) : « Calculer », puis MD5,
    /// SHA-1, SHA-256 et SHA-512, chacune copiée d'un clic ; une somme
    /// collée est comparée à celle de même longueur.
    fn checksums(self, tab: &'a Tab, entry: &'a Entry) -> El<'a> {
        use crate::checksum::{Verdict, normalize, verdict};
        let d = self.design;
        let state = tab.checksums.as_ref().filter(|c| c.path == entry.path);
        let mut c = column![self.caption(self.tr_label("Checksums"))]
            .spacing(6)
            .width(Fill);
        let sums = match state.and_then(|s| s.result.as_ref()) {
            Some(Ok(sums)) => Some(sums),
            _ => None,
        };
        match (state, sums) {
            (_, Some(sums)) => {
                for (algo, sum) in sums {
                    c = c.push(
                        column![
                            self.caption(algo.name()),
                            self.link(
                                text(sum.as_str())
                                    .size(self.size() - 1.)
                                    .font(d.typography.mono)
                                    .wrapping(text::Wrapping::Glyph),
                                Action::Peek(PeekAction::CopyChecksum(sum.clone())),
                            )
                            .padding([1, 2]),
                        ]
                        .spacing(1),
                    );
                }
                c = c.push(self.caption(self.tr_label("Click a checksum to copy it")));
            }
            (Some(state), None) if state.busy => {
                c = c.push(self.caption(self.tr_label("Computing checksums…")));
            }
            (state, None) => {
                if let Some(Err(error)) = state.and_then(|s| s.result.as_ref()) {
                    c = c.push(self.caption(error.as_str()).color(d.danger));
                }
                c = c.push(self.control("Compute checksums", Action::Peek(PeekAction::Checksum)));
            }
        }
        let expected = state.map_or("", |s| s.expected.as_str());
        c = c.push(
            text_input(self.tr_label("Paste a checksum to verify"), expected)
                .on_input(move |value| self.act(Action::Peek(PeekAction::ChecksumExpected(value))))
                .on_submit(self.act(Action::Peek(PeekAction::Checksum)))
                .padding(6)
                .size(self.size() - 1.)
                .font(d.typography.mono),
        );
        let message = match (sums, normalize(expected)) {
            _ if expected.trim().is_empty() => None,
            (_, None) => Some((
                self.tr_label("Not an MD5, SHA-1, SHA-256 or SHA-512 checksum")
                    .to_owned(),
                d.danger,
            )),
            (Some(sums), Some(_)) => match verdict(expected, sums) {
                Verdict::Matches(algo) => Some((
                    format!("{} · {}", self.tr_label("Matches"), algo.name()),
                    d.success,
                )),
                Verdict::Differs(algo) => Some((
                    format!("{} · {}", self.tr_label("Does not match"), algo.name()),
                    d.danger,
                )),
                Verdict::Empty | Verdict::Invalid => None,
            },
            (None, Some(_)) => None,
        };
        if let Some((message, color)) = message {
            c = c.push(self.body(message).color(color));
        }
        c.into()
    }

    /// L'aperçu de l'élément courant ; `magnifier` : il s'agrandit ici.
    pub(super) fn preview(
        self,
        tab: &'a Tab,
        magnifier: Option<&'a Magnifier>,
        turns: u8,
    ) -> El<'a> {
        let slot = tab.slot();
        let Some(entry) = slot.current() else {
            let label = if tab.reveal.is_some() || slot.cancel.is_some() {
                "Loading…"
            } else {
                "Select a file to preview it"
            };
            return container(self.caption(self.tr_label(label)))
                .center(Fill)
                .into();
        };
        let Some((_, preview)) = tab.preview.as_ref().filter(|(path, _)| path == &entry.path)
        else {
            // L'indicateur du Coup d'œil : ce qui se passe, d'après le nom.
            let label = if tab.preview_cancel.is_some() {
                use hyprdesk_preview::quicklook::Étape;
                match preview::step(entry) {
                    Étape::Chargement => "Loading…",
                    Étape::Conversion => "Rendering the preview…",
                    Étape::Bureautique => "Converting the document…",
                }
            } else {
                "Preview unavailable"
            };
            return container(self.caption(self.tr_label(label)))
                .center(Fill)
                .into();
        };
        let zoom = magnifier.map(|magnifier| (magnifier, tab.id));
        match preview {
            Ok(Preview::Image { handle, dimensions }) => {
                self.picture(handle, *dimensions, zoom, turns)
            }
            // L'image du moment ; l'abonnement d'animation redessine au
            // rythme des images (MLG-603).
            Ok(Preview::Animation { frames, dimensions }) => {
                self.picture(frames.current(), *dimensions, zoom, turns)
            }
            // Une page d'un document de bureautique (MLG-463), comme une
            // image ; la note dit les pages au-delà des premières.
            Ok(Preview::Document {
                handle,
                dimensions,
                note,
                ..
            }) => self.noted(note, self.picture(handle, *dimensions, zoom, turns)),
            Ok(Preview::Model { model, image }) => {
                hyprdesk_preview::visionneuse::visionneuse(model.clone())
                    .attente(image.clone())
                    .into()
            }
            // Une page web rendue : toute sa largeur, sa hauteur défile.
            Ok(Preview::Web {
                image: Some((handle, _)),
                note,
                ..
            }) => self.noted(
                note,
                scrollable(
                    container(
                        widget::image(handle.clone())
                            .width(Fill)
                            .content_fit(ContentFit::Contain),
                    )
                    .padding(10),
                )
                .width(Fill)
                .height(Fill)
                .into(),
            ),
            Ok(Preview::Web {
                image: None,
                source,
                note,
            }) => self.noted(
                note,
                scrollable(
                    container(
                        text(source.as_str())
                            .size(self.size())
                            .font(self.design.typography.mono)
                            .wrapping(text::Wrapping::WordOrGlyph),
                    )
                    .width(Fill)
                    .padding(15),
                )
                .width(Fill)
                .height(Fill)
                .into(),
            ),
            Ok(Preview::Media {
                image,
                wave,
                facts,
                note,
                ..
            }) => {
                // La lecture en cours : sa dernière image prend la place de
                // la vignette (une vidéo, une pochette).
                let player = tab.player.as_ref();
                let frame = player.and_then(|p| p.frame.as_ref());
                let art: El<'a> = match (frame, image) {
                    (Some(frame), _) => container(frame.view()).center(Fill).padding(10).into(),
                    (None, Some((handle, dimensions))) => {
                        self.picture(handle, *dimensions, zoom, turns)
                    }
                    (None, None) if !wave.is_empty() => {
                        container(container(self.wave(wave)).max_width(420))
                            .center(Fill)
                            .padding(16)
                            .into()
                    }
                    (None, None) => container(self.file_icon(Some(entry), 82.))
                        .center(Fill)
                        .into(),
                };
                // Un clic sur l'image lance ou suspend la lecture (MLG-603).
                let art: El<'a> = iced::widget::mouse_area(art)
                    .on_press(self.act(Action::Peek(PeekAction::Play)))
                    .interaction(iced::mouse::Interaction::Pointer)
                    .into();
                let playing = player.is_some_and(|p| p.playing());
                let mut transport = row![self.control(
                    if playing { "Pause" } else { "Play" },
                    Action::Peek(PeekAction::Play)
                )]
                .spacing(10)
                .align_y(Alignment::Center);
                if let Some(position) = player.and_then(|p| p.position()) {
                    transport = transport.push(self.caption(position));
                }
                match player.and_then(|p| p.problem()) {
                    Some(crate::player::Problem::NoLibmpv) => {
                        transport =
                            transport.push(self.caption(
                                self.tr_label("Playback unavailable: install mpv (libmpv)"),
                            ));
                    }
                    Some(crate::player::Problem::Failed(error)) => {
                        transport = transport.push(self.caption(error));
                    }
                    None => {}
                }
                let mut lines = column![transport].spacing(6).padding([0, 16]).width(Fill);
                for (label, value) in facts {
                    lines = lines.push(
                        row![
                            self.caption(self.tr_label(label)).width(110),
                            self.body(value.as_str()),
                        ]
                        .spacing(8),
                    );
                }
                self.noted(
                    note,
                    column![art, lines]
                        .spacing(8)
                        .padding(iced::Padding::ZERO.bottom(12))
                        .into(),
                )
            }
            Ok(Preview::Text(content)) | Ok(Preview::Hex { content, .. }) => {
                let title = matches!(preview, Ok(Preview::Hex { elf: true, .. }))
                    .then(|| self.caption("ELF"));
                let mut body = column![].spacing(8);
                if let Some(title) = title {
                    body = body.push(title);
                }
                body = body.push(
                    text(content.as_str())
                        .size(self.size())
                        .font(self.design.typography.mono)
                        .wrapping(text::Wrapping::WordOrGlyph),
                );
                scrollable(container(body).width(Fill).padding(15))
                    .width(Fill)
                    .height(Fill)
                    .into()
            }
            Ok(Preview::Markdown(items)) => {
                let style = widget::markdown::Settings::with_text_size(
                    self.size(),
                    self.app.theme(self.id),
                );
                let markdown = widget::markdown::view(items, style).map(|_| Message::Noop);
                scrollable(container(markdown).padding(18).width(Fill))
                    .width(Fill)
                    .height(Fill)
                    .into()
            }
            Ok(Preview::Link(path)) => container(
                column![
                    self.file_icon(Some(entry), 72.),
                    self.heading(self.tr_label("Link target")),
                    self.body(path.display().to_string()),
                ]
                .align_x(Alignment::Center)
                .spacing(10),
            )
            .center(Fill)
            .padding(16)
            .into(),
            Ok(Preview::Archive {
                tree,
                truncated,
                locked,
            }) => self.archive_preview(entry, tree, *truncated, *locked),
            Ok(Preview::Details) => {
                let mut body = column![
                    self.file_icon(Some(entry), 82.),
                    self.heading(entry.label.as_str()),
                    self.caption(self.lang.kind(entry.kind)),
                ]
                .spacing(10)
                .align_x(Alignment::Center);
                if let Some(occupancy) = self.occupancy(tab) {
                    body = body.push(container(occupancy).max_width(360));
                }
                scrollable(container(body).center_x(Fill).padding(16))
                    .width(Fill)
                    .height(Fill)
                    .into()
            }
            Err(error) => container(
                column![
                    self.file_icon(Some(entry), 64.),
                    self.heading(self.tr_label("Preview unavailable")),
                    self.caption(error.as_str()),
                ]
                .align_x(Alignment::Center)
                .spacing(10),
            )
            .center(Fill)
            .padding(16)
            .into(),
        }
    }

    /// L'occupation du dossier choisi (servie par hyprdesk) : total, barre
    /// empilée par catégorie et sa légende (la couleur ne porte jamais seule
    /// le sens), plus gros sous-dossiers, âge du calcul et « Actualiser ».
    pub(super) fn occupancy(self, tab: &'a Tab) -> Option<El<'a>> {
        use crate::occupancy::{self as occ, Failure};
        let state = tab.occupancy.as_ref()?;
        let lang = self.lang;
        let o = match &state.result {
            None => {
                return Some(
                    self.caption(self.tr_label("Computing folder usage…"))
                        .into(),
                );
            }
            Some(Err(Failure::Failed(message))) => {
                let mut c = column![self.caption(self.tr_label("Folder usage unavailable"))]
                    .spacing(4)
                    .align_x(Alignment::Center);
                if !message.is_empty() {
                    c = c.push(self.caption(message.as_str()));
                }
                return Some(c.into());
            }
            Some(Err(Failure::Cancelled)) => return None,
            Some(Ok(o)) => o,
        };
        let mut c = self.usage(o, false);
        let mut foot = row![
            self.caption(occ::age(lang, occ::now(), o.computed))
                .width(Fill)
        ]
        .spacing(8)
        .align_y(Alignment::Center);
        foot = if state.busy {
            foot.push(self.caption(self.tr_label("Updating…")))
        } else {
            foot.push(self.control("Refresh", Action::Peek(PeekAction::RefreshOccupancy)))
        };
        c = c.push(foot);
        Some(c.into())
    }

    /// Ce que contient un dossier ou une sélection : total, barre empilée
    /// par type et sa légende (taille, nombre, part), puis les plus gros
    /// sous-dossiers. `selection` : ceux d'une sélection multiple — les
    /// dossiers choisis, et ensemble les fichiers choisis.
    pub(super) fn usage(
        self,
        o: &'a crate::occupancy::Occupancy,
        selection: bool,
    ) -> widget::Column<'a, Message> {
        use crate::occupancy as occ;
        let lang = self.lang;
        let d = self.design;
        let tints = occ::tints(d.accent, d.surface, d.ink);
        let least = if o.complete() {
            String::new()
        } else {
            format!("{} ", self.tr_label("at least"))
        };
        let folders = match (lang.french(), o.dirs) {
            (_, 0) => String::new(),
            (false, 1) => " · 1 folder".into(),
            (false, n) => format!(" · {n} folders"),
            (true, 1) => " · 1 dossier".into(),
            (true, n) => format!(" · {n} dossiers"),
        };
        let mut c = column![self.body(format!(
            "{least}{} · {}{folders}",
            byte_size(o.size),
            occ::files(lang, o.files)
        ))]
        .spacing(8)
        .width(Fill);
        let portions = o.portions();
        if !portions.is_empty() {
            let mut bar = row![].spacing(2).height(8).width(Fill);
            for &(i, p) in &portions {
                let color = tints[i];
                bar = bar.push(
                    container(Space::new())
                        .width(iced::Length::FillPortion(p))
                        .height(8)
                        .style(move |_| container::Style {
                            background: fill(color),
                            border: Border {
                                radius: 2.0.into(),
                                ..Default::default()
                            },
                            ..Default::default()
                        }),
                );
            }
            c = c.push(bar);
            for &(i, _) in &portions {
                let name = occ::CATEGORIES[i];
                let Some(share) = o.categories.iter().find(|s| s.category == name) else {
                    continue;
                };
                let color = tints[i];
                c = c.push(
                    row![
                        container(Space::new()).width(9).height(9).style(move |_| {
                            container::Style {
                                background: fill(color),
                                border: Border {
                                    radius: 2.0.into(),
                                    ..Default::default()
                                },
                                ..Default::default()
                            }
                        }),
                        self.caption(occ::label(lang, name)).width(Fill),
                        self.caption(format!(
                            "{} · {} · {}",
                            byte_size(share.size),
                            occ::files(lang, share.files),
                            occ::percent(share.size, o.size)
                        )),
                    ]
                    .spacing(7)
                    .align_y(Alignment::Center),
                );
            }
        }
        let largest = o.largest(3);
        if !largest.is_empty() {
            c = c.push(self.caption(self.tr_label(if selection {
                "Largest selected items"
            } else {
                "Largest subfolders"
            })));
            for (name, size) in largest {
                let name = name.map_or_else(
                    || {
                        self.tr_label(if selection {
                            "Selected files"
                        } else {
                            "Files in this folder"
                        })
                        .to_owned()
                    },
                    str::to_owned,
                );
                let ratio = if o.size == 0 {
                    0.
                } else {
                    size as f32 / o.size as f32
                };
                let accent = d.accent;
                let track = mix(d.surface, d.ink, 0.15);
                c = c.push(
                    column![
                        row![
                            one_line(name, (self.size() - 2.).max(11.))
                                .color(d.ink)
                                .width(Fill),
                            self.caption(format!(
                                "{} · {}",
                                byte_size(size),
                                occ::percent(size, o.size)
                            )),
                        ]
                        .spacing(7),
                        widget::progress_bar(0.0..=1.0, ratio)
                            .girth(4)
                            .style(move |_| widget::progress_bar::Style {
                                background: iced::Background::Color(track),
                                bar: iced::Background::Color(accent),
                                border: Border {
                                    radius: 2.0.into(),
                                    ..Default::default()
                                },
                            }),
                    ]
                    .spacing(3),
                );
            }
        }
        c
    }

    /// Une image à sa place dans l'aperçu : ajustée, ou agrandie et
    /// défilante, tournée de `turns` quarts de tour.
    pub(super) fn picture(
        self,
        handle: &widget::image::Handle,
        dimensions: (u32, u32),
        magnifier: Option<(&'a Magnifier, u64)>,
        turns: u8,
    ) -> El<'a> {
        const MARGIN: f32 = 10.;
        let rotation = Rotation::Solid(Radians(turns as f32 * std::f32::consts::FRAC_PI_2));
        let Some((look, tab)) = magnifier.filter(|(look, _)| look.zoom > 1.) else {
            return container(
                widget::image(handle.clone())
                    .rotation(rotation)
                    .content_fit(ContentFit::Contain)
                    .width(Fill)
                    .height(Fill),
            )
            .center(Fill)
            .padding(MARGIN)
            .clip(true)
            .into();
        };
        let (width, height) = if turns % 2 == 1 {
            (dimensions.1, dimensions.0)
        } else {
            dimensions
        };
        let (width, height) = (width.max(1) as f32, height.max(1) as f32);
        let handle = handle.clone();
        let act = move |action| self.act(Action::Peek(PeekAction::Magnify(tab, action)));
        // Agrandie par rapport à l'image ajustée : la place compte.
        let scroller = widget::responsive(move |room| {
            let fit = ((room.width - 2. * MARGIN) / width)
                .min((room.height - 2. * MARGIN) / height)
                .max(0.001);
            let (width, height) = (width * fit * look.zoom, height * fit * look.zoom);
            scrollable(
                container(
                    widget::image(handle.clone())
                        .rotation(rotation)
                        .content_fit(ContentFit::Contain)
                        .width(width)
                        .height(height),
                )
                .center_x(width.max(room.width))
                .center_y(height.max(room.height)),
            )
            .direction(scrollable::Direction::Both {
                vertical: scrollable::Scrollbar::new(),
                horizontal: scrollable::Scrollbar::new(),
            })
            .id(look.scroll.clone())
            .on_scroll(move |view| act(Magnify::Scrolled(view)))
            .width(Fill)
            .height(Fill)
            .into()
        });
        // Agrandie, l'image se déplace au glissé (MLG-605) ; les barres
        // de défilement gardent leurs appuis.
        mouse_area(scroller)
            .on_press(act(Magnify::Grab))
            .on_release(act(Magnify::Release))
            .on_exit(act(Magnify::Release))
            .on_move(move |point| act(Magnify::Move(point)))
            .interaction(if look.grabbed() {
                iced::mouse::Interaction::Grabbing
            } else {
                iced::mouse::Interaction::Grab
            })
            .into()
    }

    /// Un aperçu et, au-dessus, la note du rendu commun (outil absent, pages
    /// au-delà des premières, page longue).
    pub(super) fn noted(self, note: &'a Option<String>, body: El<'a>) -> El<'a> {
        match note {
            Some(note) => column![
                container(self.caption(note.as_str()))
                    .padding([8, 14])
                    .width(Fill),
                body
            ]
            .height(Fill)
            .into(),
            None => body,
        }
    }

    /// La forme d'onde d'un son sans pochette : ses crêtes en barres, à
    /// l'accent du thème.
    pub(super) fn wave(self, wave: &[f32]) -> El<'a> {
        const HEIGHT: f32 = 72.;
        let color = self.design.accent;
        let mut bars = row![]
            .spacing(1)
            .height(HEIGHT)
            .width(Fill)
            .align_y(Alignment::Center);
        for &peak in wave {
            bars = bars.push(
                container(Space::new())
                    .width(Fill)
                    .height((peak.clamp(0., 1.) * HEIGHT).max(2.))
                    .style(move |_| container::Style {
                        background: fill(color),
                        border: Border {
                            radius: 1.0.into(),
                            ..Default::default()
                        },
                        ..Default::default()
                    }),
            );
        }
        bars.into()
    }
}

/// Les segments cliquables d'un chemin (MLG-579) : `/`, puis chaque dossier
/// suivi de `/`, puis le nom ; chacun avec le chemin à montrer sélectionné
/// dans son dossier : l'élément suivant du chemin, l'élément lui-même pour
/// son nom et pour son dossier.
pub(crate) fn path_segments(path: &Path) -> Vec<(String, PathBuf)> {
    let parts: Vec<_> = path.components().collect();
    let mut prefix = PathBuf::new();
    let mut prefixes = Vec::with_capacity(parts.len());
    for part in &parts {
        prefix.push(part);
        prefixes.push(prefix.clone());
    }
    let last = parts.len().saturating_sub(1);
    parts
        .iter()
        .enumerate()
        .map(|(index, part)| {
            let name = part.as_os_str().to_string_lossy();
            let label = match part {
                std::path::Component::RootDir => "/".to_owned(),
                _ if index < last => format!("{name}/"),
                _ => name.into_owned(),
            };
            (label, prefixes[(index + 1).min(last)].clone())
        })
        .collect()
}
