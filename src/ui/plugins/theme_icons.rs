//! Thème → Thèmes, section Icônes : le thème d'icônes, l'import d'un thème
//! FreeDesktop.org (MLG-520) et le pack d'icônes SmartUI des fichiers et
//! emplacements (MLG-519), avec son option et sa couleur. Les icônes
//! d'applications de SmartUI sont dans IA → SmartUI design.
//!
//! Le pack se dessine en arrière-plan par `hyprdesk smartui pack`, dont
//! chaque ligne de sortie avance la progression ; à la fin, le bureau relit
//! ses icônes et `desktop.json` est republié (HyprFiles relit les siennes).

use std::path::PathBuf;

use crate::config::Rgba;
use crate::i18n::text;
use crate::ui::color_picker::{Picker, PickerMsg, well};
use iced::widget::{Space, button, column, container, pick_list, row, svg};
use iced::{Alignment, Border, Color, Element, Length, Task};

use super::super::{App, Msg as UiMsg};
use super::theme;

/// Icônes du pack montrées en aperçu : toutes celles dessinées.
const PREVIEW: usize = usize::MAX;

/// État de la section, porté par celui du paquet Thème.
#[derive(Default)]
pub struct State {
    pub themes: Vec<String>,
    /// Thème du système (GTK), montré quand hyprdesk n'en impose pas.
    pub system: Option<String>,
    pub drawn: usize,
    pub total: usize,
    pub preview: Vec<svg::Handle>,
    /// Dessin du pack en cours : dernière ligne de progression.
    pub job: Option<String>,
    pub report: Option<Result<String, String>>,
    pub importing: bool,
    /// Saisie de « Ajouter un type » (extensions séparées par des virgules).
    pub add: String,
    /// Couleur du pack : sélecteur ouvert, saisie `#rrggbb` en cours.
    pub picker: Option<Picker>,
    pub hex: Option<String>,
}

#[derive(Debug, Clone)]
pub enum Msg {
    /// Thèmes installés, thème du système, état du pack et aperçu.
    Loaded {
        themes: Vec<String>,
        system: Option<String>,
        drawn: usize,
        total: usize,
        preview: Vec<Vec<u8>>,
    },
    Theme(String),
    /// Revenir au thème du système.
    SystemTheme,
    /// Pack des fichiers actif.
    Pack(bool),
    /// Le pack suit l'accent du thème (sinon : sa couleur à lui).
    FollowAccent(bool),
    PackColor(Rgba),
    OpenPicker,
    Picker(PickerMsg),
    PickerApply,
    PickerCancel,
    Hex(String),
    HexSubmit,
    /// Dessine le pack : les icônes manquantes, ou toutes.
    Draw(bool),
    /// Ajoute au pack les types des fichiers de l'utilisateur, puis dessine.
    Complete,
    AddInput(String),
    /// Ajoute au pack les types saisis, puis dessine.
    AddTypes,
    Line(String),
    Drawn(Result<String, String>),
    Import(bool),
    Picked(Option<PathBuf>),
    Imported(Result<(Vec<String>, Vec<String>), String>),
}

fn wrap(m: Msg) -> UiMsg {
    theme::wrap(theme::Msg::Icons(m))
}

/// Relit les thèmes installés et l'état du pack.
pub fn load() -> Task<UiMsg> {
    Task::perform(
        async {
            tokio::task::spawn_blocking(|| {
                let (drawn, total, files) = crate::smartui_pack::status(PREVIEW);
                Msg::Loaded {
                    themes: crate::launch::icon_themes()
                        .into_iter()
                        .filter(|t| t != crate::smartui::THEME_NAME)
                        .collect(),
                    system: hyprdesk_files::icons::system_theme(),
                    drawn,
                    total,
                    preview: files.iter().filter_map(|p| std::fs::read(p).ok()).collect(),
                }
            })
            .await
            .ok()
        },
        |m| m.map_or(UiMsg::Noop, wrap),
    )
}

/// `hyprdesk smartui pack [--force | --discover | --add <types>]`, sa sortie
/// ligne à ligne.
fn draw(config: PathBuf, args: Vec<String>) -> Task<UiMsg> {
    let (tx, rx) = iced::futures::channel::mpsc::unbounded::<Msg>();
    std::thread::spawn(move || {
        let result = (|| -> Result<String, String> {
            use std::io::{BufRead, Read};
            let exe = std::env::current_exe().map_err(|e| e.to_string())?;
            let mut cmd = std::process::Command::new(exe);
            cmd.arg("--config")
                .arg(&config)
                .args(["smartui", "pack"])
                .stdout(std::process::Stdio::piped())
                .stderr(std::process::Stdio::piped());
            cmd.args(&args);
            let mut child = cmd.spawn().map_err(|e| e.to_string())?;
            let mut last = String::new();
            if let Some(out) = child.stdout.take() {
                for line in std::io::BufReader::new(out).lines().map_while(Result::ok) {
                    last.clone_from(&line);
                    let _ = tx.unbounded_send(Msg::Line(line));
                }
            }
            let mut errors = String::new();
            if let Some(mut err) = child.stderr.take() {
                let _ = err.read_to_string(&mut errors);
            }
            let status = child.wait().map_err(|e| e.to_string())?;
            if status.success() {
                Ok(last)
            } else {
                Err(format!("{last}\n{}", errors.trim()).trim().to_string())
            }
        })();
        let _ = tx.unbounded_send(Msg::Drawn(result));
    });
    Task::stream(rx).map(wrap)
}

impl App {
    pub(in crate::ui) fn theme_icons_section<'a>(&'a self, st: &'a State) -> Element<'a, UiMsg> {
        let g = &self.cfg.general;
        let font = self.font;
        let dim = self.ink().dim;
        let accent = super::super::color(g.theme.accent, 1.0);
        let warn = crate::ui::tone::warning();
        let small = |s: String| {
            text(s)
                .font(font)
                .size(crate::ui::tokens::ts(12.0))
                .color(dim)
        };
        let report = |r: &Option<Result<String, String>>| -> Option<Element<'_, UiMsg>> {
            r.as_ref().map(|r| match r {
                Ok(m) => text(m.clone())
                    .font(font)
                    .size(crate::ui::tokens::ts(12.0))
                    .color(accent)
                    .into(),
                Err(e) => text(e.clone())
                    .font(font)
                    .size(crate::ui::tokens::ts(12.0))
                    .color(warn)
                    .into(),
            })
        };
        let action = |label: &'static str, msg: Option<Msg>, primary: bool| {
            let on = msg.is_some();
            self.focusable_when(
                button(text(label).font(font).size(crate::ui::tokens::ts(12.0)))
                    .padding([4, 10])
                    .style(if primary {
                        button::primary
                    } else {
                        button::secondary
                    })
                    .on_press_maybe(msg.map(wrap)),
                on,
            )
        };

        // Thème d'icônes : choisi, sinon celui du système.
        let placeholder = match &st.system {
            Some(s) => crate::tr!("Thème du système ({s})", s = s.as_str()),
            None => crate::i18n::tr("Thème du système").to_string(),
        };
        let mut chooser = row![
            self.choosable(
                pick_list(st.themes.clone(), g.icon_theme.clone(), |t| wrap(
                    Msg::Theme(t)
                ))
                .font(font)
                .placeholder(placeholder)
                .width(440)
            ),
        ]
        .spacing(10)
        .align_y(Alignment::Center);
        if g.icon_theme.is_some() {
            chooser = chooser.push(action("Thème du système", Some(Msg::SystemTheme), false));
        }
        let importing = st.importing;
        let import = row![
            action(
                "Importer un thème d'icônes…",
                (!importing).then_some(Msg::Import(false)),
                false
            ),
            action(
                "Importer un dossier…",
                (!importing).then_some(Msg::Import(true)),
                false
            ),
        ]
        .spacing(8);

        // Pack SmartUI.
        let running = st.job.is_some();
        let missing = st.drawn < st.total;
        let mut pack = column![
            row![
                text(crate::tr!(
                    "Pack SmartUI : {n} icônes de fichiers et d'emplacements dessinées sur {t}",
                    n = st.drawn,
                    t = st.total
                ))
                .font(font)
                .size(crate::ui::tokens::ts(13.0))
                .width(Length::Fill),
                action(
                    "Dessiner les icônes manquantes",
                    (!running && missing).then_some(Msg::Draw(false)),
                    true
                ),
                action(
                    "Tout redessiner",
                    (!running && st.drawn > 0).then_some(Msg::Draw(true)),
                    false
                ),
            ]
            .spacing(10)
            .align_y(Alignment::Center),
            // Compléter le pack : les types des fichiers de l'utilisateur, ou
            // ceux qu'il saisit ; gardés, puis dessinés.
            row![
                action(
                    "Compléter avec mes fichiers",
                    (!running).then_some(Msg::Complete),
                    false
                ),
                self.focusable(
                    iced::widget::text_input(
                        crate::i18n::tr("Ajouter un type : .iso, .blend…"),
                        &st.add
                    )
                    .font(font)
                    .size(crate::ui::tokens::ts(13.0))
                    .padding(6)
                    .width(260)
                    .on_input(|v| wrap(Msg::AddInput(v)))
                    .on_submit_maybe((!running).then(|| wrap(Msg::AddTypes)))
                ),
                action(
                    "Ajouter",
                    (!running && !st.add.trim().is_empty()).then_some(Msg::AddTypes),
                    false
                ),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
            small(
                crate::i18n::tr(
                    "Compléter : cherche dans votre dossier personnel les types de fichiers que \
                     le pack ne dessine pas encore, les ajoute au pack et les dessine."
                )
                .to_string()
            ),
        ]
        .spacing(8);
        if let Some(line) = &st.job {
            pack = pack.push(small(if line.is_empty() {
                crate::i18n::tr("Préparation…").to_string()
            } else {
                // « 12/77 folder-music » : le compte, puis la dernière écrite.
                let progress = line.split_once(' ').filter(|(count, _)| {
                    count.split_once('/').is_some_and(|(a, b)| {
                        a.parse::<usize>().is_ok() && b.parse::<usize>().is_ok()
                    })
                });
                let line = match progress {
                    Some((count, name)) => {
                        crate::tr!("{c} dessinées, dernière : {n}", c = count, n = name)
                    }
                    None => line.clone(),
                };
                crate::tr!("Dessin en cours : {l}", l = line.as_str())
            }));
        }

        // Couleur du pack : l'accent du thème, ou la sienne.
        let follow = g.icon_pack_accent.is_none();
        let current = g.icon_pack_accent.unwrap_or(g.theme.accent);
        let fg = super::super::color(g.theme.fg, 1.0);
        let dot = move |c: Rgba, selected: bool| {
            let col = super::super::color(c, 1.0);
            container(Space::new().width(22).height(22)).style(move |_| container::Style {
                background: Some(col.into()),
                border: Border::default()
                    .rounded(11.0)
                    .width(if selected { 3 } else { 1 })
                    .color(if selected {
                        accent
                    } else {
                        Color { a: 0.3, ..fg }
                    }),
                ..Default::default()
            })
        };
        let mut colour = column![
            row![
                text(crate::i18n::tr("Couleur des icônes"))
                    .font(font)
                    .size(crate::ui::tokens::ts(13.0))
                    .width(Length::Fill),
                self.focusable(
                    self.toggle(follow)
                        .label(crate::i18n::tr("Suivre l'accent du thème"))
                        .font(font)
                        .on_toggle(|v| wrap(Msg::FollowAccent(v)))
                ),
            ]
            .spacing(10)
            .align_y(Alignment::Center)
        ]
        .spacing(8);
        if !follow {
            let swatches = row(super::super::panel::SWATCHES.iter().map(|&c| {
                self.focusable(
                    button(dot(c, c == current))
                        .padding(0)
                        .style(|_, _| button::Style::default())
                        .on_press(wrap(Msg::PackColor(c))),
                )
            }))
            .spacing(8)
            .wrap()
            .vertical_spacing(8);
            let draft = st
                .hex
                .clone()
                .unwrap_or_else(|| crate::settings::hex(current));
            colour = colour.push(
                row![
                    swatches,
                    Space::new().width(Length::Fill),
                    well(
                        current,
                        22.0,
                        st.picker.is_some(),
                        accent,
                        Color { a: 0.3, ..fg },
                        wrap(Msg::OpenPicker),
                    ),
                    self.focusable(
                        iced::widget::text_input(crate::i18n::tr("#rrggbb"), &draft)
                            .font(font)
                            .size(crate::ui::tokens::ts(13.0))
                            .on_input(|v| wrap(Msg::Hex(v)))
                            .on_submit(wrap(Msg::HexSubmit))
                            .padding(6)
                            .width(96)
                    ),
                ]
                .spacing(10)
                .align_y(Alignment::Center),
            );
            if let Some(pk) = &st.picker {
                colour = colour.push(pk.view(
                    font,
                    fg,
                    dim,
                    |m| wrap(Msg::Picker(m)),
                    wrap(Msg::PickerApply),
                    wrap(Msg::PickerCancel),
                ));
            }
        }
        colour = colour.push(small(
            crate::i18n::tr(
                "Les icônes sont recolorisées sur place, sans redessin : la teinte propre d'un \
                 type (le rouge du PDF) reste.",
            )
            .to_string(),
        ));
        pack = pack.push(colour);
        if !st.preview.is_empty() {
            pack = pack.push(
                row(st
                    .preview
                    .iter()
                    .map(|h| svg(h.clone()).width(40).height(40).into()))
                .spacing(8)
                .wrap()
                .vertical_spacing(8),
            );
        }

        // Les trois étages de la recherche d'une icône, dans leur ordre : le
        // thème SmartUI (absent de la liste : l'option le pose par-dessus),
        // le thème de base, hicolor.
        let home = std::env::var("HOME").unwrap_or_default();
        let dir = crate::smartui::theme_dir().display().to_string();
        let dir = match dir.strip_prefix(&home) {
            Some(rest) if !home.is_empty() => format!("~{rest}"),
            _ => dir,
        };
        let base = g
            .icon_theme
            .clone()
            .or_else(|| st.system.clone())
            .unwrap_or_else(|| "hicolor".into());
        let step = |n: u8, title: String, note: String| {
            column![
                text(format!("{n}. {title}"))
                    .font(iced::Font {
                        weight: iced::font::Weight::Semibold,
                        ..font
                    })
                    .size(crate::ui::tokens::ts(13.0)),
                small(note),
            ]
            .spacing(2)
        };
        let indent = |e: Element<'a, UiMsg>| -> Element<'a, UiMsg> {
            iced::widget::container(e)
                .padding(iced::Padding {
                    left: 18.0,
                    ..iced::Padding::ZERO
                })
                .into()
        };
        let mut out = column![
            self.section("Icônes"),
            small(
                crate::i18n::tr(
                    "Une icône est cherchée de thème en thème, dans cet ordre : le premier qui \
                     l'a gagne. Tous suivent le format FreeDesktop.org Icon Theme."
                )
                .to_string()
            ),
            row![
                step(
                    1,
                    crate::i18n::tr("HyprDesk SmartUI").to_string(),
                    if g.icon_pack {
                        crate::tr!(
                            "Le pack des fichiers et des emplacements, livré avec hyprdesk et \
                             complété ici. Les icônes d'applications se règlent dans IA → \
                             SmartUI design. Dossier {d}.",
                            d = dir
                        )
                    } else {
                        crate::tr!(
                            "Inactif : le pack est coupé. Ses icônes restent dans {d}.",
                            d = dir
                        )
                    }
                )
                .width(Length::Fill),
                self.focusable(
                    self.toggle(g.icon_pack)
                        .label(crate::i18n::tr("Utiliser le pack SmartUI"))
                        .font(font)
                        .on_toggle(|v| wrap(Msg::Pack(v)))
                ),
            ]
            .spacing(10)
            .align_y(Alignment::Center),
            indent(pack.into()),
            step(
                2,
                crate::tr!("Thème de base : {t}", t = base.as_str()),
                crate::i18n::tr(
                    "Tout ce que SmartUI n'a pas dessiné. Le thème du système, sinon un thème \
                     installé ou importé."
                )
                .to_string()
            ),
            indent(column![chooser, import].spacing(10).into()),
            step(
                3,
                "hicolor".to_string(),
                crate::i18n::tr("Le dernier recours commun à toutes les applications.").to_string()
            ),
        ]
        .spacing(10);
        // Compte rendu du dernier import ou du dernier dessin du pack.
        if let Some(r) = report(&st.report) {
            out = out.push(r);
        }
        out.into()
    }

    pub(in crate::ui) fn theme_icons_update(&mut self, msg: Msg) -> Task<UiMsg> {
        let Some(panel) = self.panel.as_mut() else {
            return Task::none();
        };
        let st = &mut panel.theme.icons;
        match msg {
            Msg::Loaded {
                themes,
                system,
                drawn,
                total,
                preview,
            } => {
                st.themes = themes;
                st.system = system;
                st.drawn = drawn;
                st.total = total;
                st.preview = preview.into_iter().map(svg::Handle::from_memory).collect();
                Task::none()
            }
            Msg::Theme(t) => {
                self.settings.icon_theme = Some(t);
                self.commit()
            }
            Msg::SystemTheme => {
                self.settings.icon_theme = None;
                self.commit()
            }
            Msg::Pack(v) => {
                self.settings.icon_pack = Some(v);
                self.commit()
            }
            Msg::FollowAccent(v) => {
                st.picker = None;
                st.hex = None;
                // Quitter l'accent : on part de lui, puis on le change.
                self.settings.icon_pack_accent = (!v).then_some(self.cfg.general.theme.accent);
                self.commit()
            }
            Msg::PackColor(c) => {
                st.picker = None;
                st.hex = None;
                self.settings.icon_pack_accent = Some(Rgba(c.0, c.1, c.2, 0xff));
                self.commit()
            }
            Msg::OpenPicker => {
                let g = &self.cfg.general;
                let initial = st
                    .hex
                    .as_deref()
                    .and_then(|v| Rgba::parse(v.trim()))
                    .unwrap_or(g.icon_pack_accent.unwrap_or(g.theme.accent));
                st.picker = match st.picker {
                    Some(_) => None,
                    None => Some(Picker::new(initial)),
                };
                Task::none()
            }
            Msg::Picker(m) => {
                if let Some(pk) = st.picker.as_mut() {
                    pk.update(m);
                }
                Task::none()
            }
            Msg::PickerCancel => {
                st.picker = None;
                Task::none()
            }
            Msg::PickerApply => match st.picker.take() {
                Some(pk) => self.theme_icons_update(Msg::PackColor(pk.color())),
                None => Task::none(),
            },
            Msg::Hex(v) => {
                st.hex = Some(v);
                Task::none()
            }
            Msg::HexSubmit => match st.hex.take().and_then(|v| Rgba::parse(v.trim())) {
                Some(c) => self.theme_icons_update(Msg::PackColor(c)),
                None => {
                    st.report = Some(Err(crate::i18n::tr("Couleur illisible (#rrggbb)").into()));
                    Task::none()
                }
            },
            Msg::Draw(force) => {
                if st.job.is_some() {
                    return Task::none();
                }
                st.job = Some(String::new());
                st.report = None;
                let args = if force {
                    vec!["--force".into()]
                } else {
                    Vec::new()
                };
                draw(self.config_path.clone(), args)
            }
            Msg::Complete => {
                if st.job.is_some() {
                    return Task::none();
                }
                st.job = Some(String::new());
                st.report = None;
                draw(self.config_path.clone(), vec!["--discover".into()])
            }
            Msg::AddInput(v) => {
                st.add = v;
                Task::none()
            }
            Msg::AddTypes => {
                let types = st.add.trim().to_string();
                if st.job.is_some() || types.is_empty() {
                    return Task::none();
                }
                st.add.clear();
                st.job = Some(String::new());
                st.report = None;
                draw(self.config_path.clone(), vec!["--add".into(), types])
            }
            Msg::Line(line) => {
                st.job = Some(line);
                // L'icône d'avant est faite : compte et aperçu à jour.
                load()
            }
            Msg::Drawn(r) => {
                st.job = None;
                st.report = Some(r);
                // Le bureau relit ses icônes ; HyprFiles, à la republication.
                let cfg = self.cfg.clone();
                let change = crate::desktop_context::next_change();
                let publish = Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || {
                            crate::desktop_context::publish_change(change, &cfg.general)
                        })
                        .await
                    },
                    |_| UiMsg::Noop,
                );
                Task::batch([load(), self.reload_icons(), publish])
            }
            Msg::Import(folder) => {
                st.importing = true;
                st.report = None;
                let start = std::env::var_os("HOME").map(PathBuf::from);
                if folder {
                    Task::perform(
                        crate::portal::pick_folder(
                            crate::i18n::tr("Importer un dossier de thème d'icônes").into(),
                            start,
                        ),
                        |p| wrap(Msg::Picked(p)),
                    )
                } else {
                    Task::perform(
                        crate::portal::pick_file_of(
                            crate::i18n::tr("Importer un thème d'icônes").into(),
                            start,
                            crate::i18n::tr("Thèmes d'icônes (archives)").into(),
                            crate::icon_import::GLOBS
                                .iter()
                                .map(|g| g.to_string())
                                .collect(),
                        ),
                        |p| wrap(Msg::Picked(p)),
                    )
                }
            }
            Msg::Picked(None) => {
                st.importing = false;
                Task::none()
            }
            Msg::Picked(Some(source)) => Task::perform(
                async move {
                    tokio::task::spawn_blocking(move || {
                        let dest = crate::icon_import::user_icons_dir()
                            .ok_or_else(|| "HOME".to_string())?;
                        crate::icon_import::import(&source, &dest)
                            .map(|r| (r.installed, r.existing))
                    })
                    .await
                    .unwrap_or_else(|e| Err(e.to_string()))
                },
                |r| wrap(Msg::Imported(r)),
            ),
            Msg::Imported(r) => {
                st.importing = false;
                let mut tasks = vec![load()];
                let report = match r {
                    Err(e) => Err(crate::tr!("Import refusé : {e}", e = e)),
                    Ok((installed, existing)) => {
                        let mut parts = Vec::new();
                        if !installed.is_empty() {
                            parts.push(crate::tr!("installé : {l}", l = installed.join(", ")));
                        }
                        if !existing.is_empty() {
                            parts.push(crate::tr!("déjà présent : {l}", l = existing.join(", ")));
                        }
                        // Un seul thème apporté : il devient le thème d'icônes.
                        let only = match (installed.as_slice(), existing.as_slice()) {
                            ([one], []) | ([], [one]) => Some(one.clone()),
                            _ => None,
                        };
                        if let Some(one) = only {
                            parts.push(crate::tr!("thème d'icônes : {t}", t = one.as_str()));
                            self.settings.icon_theme = Some(one);
                            tasks.push(self.commit());
                        }
                        Ok(parts.join(" ; "))
                    }
                };
                if let Some(p) = self.panel.as_mut() {
                    p.theme.icons.report = Some(report);
                }
                Task::batch(tasks)
            }
        }
    }
}
