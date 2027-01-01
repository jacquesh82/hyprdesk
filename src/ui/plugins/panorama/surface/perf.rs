//! Page Système (widget `perf`) : un bloc par sujet, qui prend la place de
//! ceux qu'on ne montre pas, et l'écran où se choisissent les indicateurs.
//! Données, choix et répartition : `crate::panorama::perf`.

use std::collections::VecDeque;
use std::time::Duration;

use iced::widget::canvas::{self, Path, Stroke};
use iced::widget::{Space, button, column, container, row, scrollable, text};
use iced::{Alignment, Border, Color, Element, Font, Length, Point, Rectangle, Size, Task};

use super::panes::Surf;
use super::{App, Msg, PMsg, TICK, entrance, fx, touch, wrap};
use crate::panorama::perf::{self, Block, Disk, Reading, Want};

/// Couleur d'un bloc, sur fond sombre et sur fond clair. Série vérifiée pour
/// les daltonismes dans l'ordre de la page ; chaque bloc porte aussi son nom.
fn tint(block: Block, bg: Color, accent: Color) -> Color {
    let dark = bg.relative_luminance() <= 0.4;
    let c = |on_dark: u32, on_light: u32| {
        let v = if dark { on_dark } else { on_light };
        Color::from_rgb8((v >> 16) as u8, (v >> 8) as u8, v as u8)
    };
    match block {
        Block::Cpu => c(0x3987e5, 0x257de0),
        Block::Gpu => c(0x199e70, 0x008a17),
        Block::Net => c(0xe76624, 0xf47230),
        Block::Mem => c(0x9085e9, 0x6a4ce2),
        Block::Storage => c(0xc98500, 0xf2a600),
        Block::More => accent,
    }
}

/// Unité d'octets dans la langue de l'interface.
fn unit(prefix: &str) -> String {
    match crate::i18n::current() {
        crate::i18n::Lang::Fr => format!("{prefix}o"),
        crate::i18n::Lang::En => format!("{prefix}B"),
    }
}

const KIB: f64 = 1024.0;

/// Taille : nombre et unité, celle de `like` (une part se lit dans l'unité de
/// son total).
fn bytes_as(v: u64, like: u64) -> (String, String) {
    let (div, prefix) = match like as f64 {
        n if n >= 1000.0 * KIB * KIB * KIB => (KIB.powi(4), "Ti"),
        n if n >= 1000.0 * KIB * KIB => (KIB.powi(3), "Gi"),
        _ => (KIB.powi(2), "Mi"),
    };
    let n = v as f64 / div;
    (
        if n >= 100.0 || prefix == "Mi" {
            format!("{n:.0}")
        } else {
            format!("{n:.1}")
        },
        unit(prefix),
    )
}

/// Débit : nombre et unité.
fn rate(v: f64) -> (String, String) {
    if v < 1000.0 * KIB {
        (format!("{:.0}", v / KIB), format!("{}/s", unit("Ki")))
    } else {
        let n = v / KIB / KIB;
        (
            if n < 10.0 {
                format!("{n:.1}")
            } else {
                format!("{n:.0}")
            },
            format!("{}/s", unit("Mi")),
        )
    }
}

fn rate_text(v: f64) -> String {
    let (n, u) = rate(v);
    format!("{n} {u}")
}

/// « 525 sur 916 Gio ».
fn part_text(used: u64, total: u64) -> String {
    let (total_n, total_u) = bytes_as(total, total);
    crate::tr!(
        "{used} sur {total}",
        used = bytes_as(used, total).0,
        total = format!("{total_n} {total_u}")
    )
}

fn share(used: u64, total: u64) -> f32 {
    if total == 0 {
        0.0
    } else {
        (used as f64 / total as f64).clamp(0.0, 1.0) as f32
    }
}

/// « 1 j 6 h », « 3 h 24 ».
fn uptime_text(s: u64) -> String {
    let (d, h, m) = (s / 86400, s % 86400 / 3600, s % 3600 / 60);
    if d > 0 {
        crate::tr!("{d} j {h} h", d = d.to_string(), h = h.to_string())
    } else {
        format!("{h} h {m:02}")
    }
}

/// Une mesure secondaire d'un bloc.
struct Stat {
    label: &'static str,
    value: f64,
    shown: String,
    unit: String,
    /// Part remplie, pour une réglette.
    share: Option<f32>,
}

/// Mesures d'un bloc à courbe.
struct Figure<'a> {
    block: Block,
    title: &'static str,
    /// Grand chiffre : (valeur, texte, unité).
    hero: Option<(f64, String, String)>,
    stats: Vec<Stat>,
    history: Option<&'a VecDeque<f32>>,
    scale: f32,
    legend: fn(f32) -> String,
}

/// Mesures d'écran partagées par les blocs : `u` met une cote de la maquette
/// (720 px de haut) à l'échelle, `t` une taille de texte.
#[derive(Clone, Copy)]
pub(super) struct Pen {
    pub u: f32,
    pub t: f32,
    pub fg: Color,
    pub dim: Color,
    pub font: Font,
}

impl Pen {
    pub(super) fn text<'a>(
        &self,
        s: impl text::IntoFragment<'a>,
        size: f32,
        c: Color,
    ) -> text::Text<'a> {
        text(s)
            .size(self.px(size))
            .font(self.font)
            .color(c)
            .wrapping(text::Wrapping::None)
    }
    pub(super) fn px(&self, size: f32) -> f32 {
        (size * self.t).max(11.0)
    }
    pub(super) fn strong(&self) -> Font {
        Font {
            weight: iced::font::Weight::Semibold,
            ..self.font
        }
    }
    /// Barre de couleur et nom du bloc.
    pub(super) fn title<'a>(&self, label: String, tint: Color) -> Element<'a, Msg> {
        let h = 28.0 * self.u;
        row![
            container(Space::new())
                .width(10.0 * self.u)
                .height(h)
                .style(move |_| container::Style {
                    background: Some(tint.into()),
                    border: Border::default().rounded(h),
                    ..Default::default()
                }),
            self.text(label, 28.0, self.fg).font(self.strong()),
        ]
        .spacing(14.0 * self.u)
        .align_y(Alignment::Center)
        .height(TITLE * self.u)
        .into()
    }
    /// Réglette remplie à `share`.
    pub(super) fn meter<'a>(&self, share: f32, height: f32, tint: Color) -> Element<'a, Msg> {
        let h = (height * self.u).max(4.0);
        wonderful_iced::progress(share)
            .thickness(h)
            .color(tint)
            .track(fx::alpha(tint, 0.28))
            .into()
    }
    /// Chiffre qui roule, suivi de son unité ; `height` : la ligne, exacte.
    pub(super) fn figure<'a>(
        &self,
        (value, shown, unit): (f64, String, String),
        size: f32,
        unit_size: f32,
        height: f32,
    ) -> Element<'a, Msg> {
        let px = self.px(size);
        container(
            row![
                wonderful_iced::number(value, shown)
                    .size(px)
                    .font(Font {
                        weight: iced::font::Weight::Medium,
                        ..self.font
                    })
                    .color(self.fg),
                // Même ligne de base que le chiffre, à l'œil.
                container(self.text(unit, unit_size, self.dim)).padding(iced::Padding {
                    bottom: (px - self.px(unit_size)) * 0.17,
                    ..iced::Padding::ZERO
                }),
            ]
            .spacing(px * 0.12)
            .align_y(Alignment::End),
        )
        .height(height)
        .center_y(height)
        .into()
    }
}

/// Hauteurs de la maquette (720 px de haut).
const TITLE: f32 = 36.0;
const PAD: f32 = 24.0;
const GAP: f32 = 18.0;
const HERO: f32 = 104.0;
const HERO_LINE: f32 = 116.0;
const STAT_LINE: f32 = 94.0;
const AXIS: f32 = 32.0;
/// Bouton de réglage, tuile de KPerf.
const KEY: f32 = 96.0;

impl App {
    pub(super) fn panorama_perf_pen(&self, area: Size) -> Pen {
        let (_, fg, _) = self.panorama_palette();
        let u = (area.width.min(area.height) / 720.0).clamp(0.5, 1.5);
        Pen {
            u,
            t: u * self
                .cfg
                .general
                .panorama
                .design
                .text_scale
                .clamp(0.75, 1.25),
            fg,
            dim: fx::alpha(fg, 0.78),
            font: self.panorama_font(),
        }
    }

    /// La page Système est à l'écran.
    pub(super) fn panorama_perf_shown(&self) -> bool {
        !self.panorama_asleep()
            && self.panorama_surfs().iter().any(|s| {
                !self.panorama.hidden.contains(&s.key)
                    && self
                        .panorama_geo(s)
                        .panes
                        .iter()
                        .any(|p| p.widget == perf::ID)
            })
    }

    /// Une courbe de la page Système défile à l'écran.
    pub(super) fn panorama_perf_curves(&self) -> bool {
        let list = &self.cfg.general.panorama.design.indicators;
        !self.panorama.perf.editing
            && ["cpu_hist", "gpu_hist", "net_hist"]
                .iter()
                .any(|id| perf::shown(list, id))
            && self.panorama_perf_shown()
    }

    /// Relevé de la page, si elle est à l'écran et qu'aucun n'est en route.
    pub(super) fn panorama_perf_tick(&mut self) -> Task<Msg> {
        if self.panorama.perf.busy || !self.panorama_perf_shown() {
            return Task::none();
        }
        self.panorama.perf.busy = true;
        let list = &self.cfg.general.panorama.design.indicators;
        let top = perf::shown(list, "top");
        let gpu = self.panorama.perf.reading.is_none()
            || ["gpu", "gpu_hist", "gpu_temp", "vram"]
                .iter()
                .any(|id| perf::shown(list, id));
        let sampler = self.panorama.perf.sampler.clone();
        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || {
                    let mut s = sampler
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner);
                    s.read(top, gpu)
                })
                .await
                .ok()
            },
            |r| wrap(PMsg::PerfRead(r.map(Box::new))),
        )
    }

    pub(super) fn panorama_perf_update(&mut self, m: PMsg) -> Task<Msg> {
        if !matches!(m, PMsg::PerfRead(_) | PMsg::PerfDisks(_)) {
            self.panorama.last_press = Some(std::time::Instant::now());
        }
        match m {
            PMsg::PerfRead(None) => {
                self.panorama.perf.busy = false;
                Task::none()
            }
            PMsg::PerfRead(Some(mut r)) => {
                // Une fenêtre donne sa classe : le nom de son application, à
                // défaut ce que l'identifiant a de lisible.
                for (name, _) in &mut r.top {
                    let app = crate::ui::force_quit::app_name(name, &self.apps);
                    *name = if app == *name {
                        perf::readable(name)
                    } else {
                        app
                    };
                }
                let limit = self.cfg.general.panorama.design.history_seconds as usize;
                self.panorama.perf.push(*r, limit);
                Task::none()
            }
            PMsg::PerfDisks(d) => {
                self.panorama.perf.mounted = d;
                Task::none()
            }
            PMsg::PerfEdit(on) => {
                self.panorama.perf.editing = on;
                Task::none()
            }
            PMsg::PerfToggle(id) => self.panorama_save_cfg(|c| {
                c.design.indicators = perf::toggle(&c.design.indicators, &id)
            }),
            PMsg::PerfReset => {
                self.panorama_save_cfg(|c| c.design.indicators = perf::DEFAULT.into())
            }
            PMsg::PerfOpen => self.open_perfmon(&[]).unwrap_or_else(Task::none),
            _ => Task::none(),
        }
    }

    /// Disques proposés : ceux du dernier relevé, et les retirés débranchés.
    pub(in crate::ui) fn panorama_perf_disks(&self) -> Vec<String> {
        let mut out: Vec<String> = self
            .panorama
            .perf
            .reading
            .iter()
            .flat_map(|r| r.disks.iter().map(|d| d.point.clone()))
            .collect();
        if out.is_empty() {
            out.clone_from(&self.panorama.perf.mounted);
        }
        for d in perf::hidden_disks(&self.panorama_cfg().design.indicators) {
            if !out.contains(&d) {
                out.push(d);
            }
        }
        out
    }

    /// Lignes à cocher d'un bloc : (identifiant, libellé).
    pub(in crate::ui) fn panorama_perf_choices(
        &self,
        block: Block,
        items: &[(&'static str, &'static str)],
    ) -> Vec<(String, String)> {
        let seconds = self.panorama_cfg().design.history_seconds;
        let mut out: Vec<(String, String)> = Vec::new();
        if block == Block::Storage {
            out.extend(
                self.panorama_perf_disks()
                    .iter()
                    .map(|p| (perf::disk_id(p), perf::disk_name(p))),
            );
        }
        out.extend(
            items
                .iter()
                .filter(|(id, _)| *id != "kperf" || crate::companion::perfmon_installed())
                .map(|(id, label)| {
                    let label = if id.ends_with("_hist") {
                        crate::tr!("Courbe ({n} s)", n = format!("{seconds:.0}"))
                    } else {
                        crate::i18n::tr(label).to_string()
                    };
                    (id.to_string(), label)
                }),
        );
        out
    }

    /// La page Système dans `area`, points de pages compris si elle prend tout
    /// l'écran.
    pub(super) fn panorama_perf<'a>(
        &'a self,
        s: &Surf,
        area: Size,
        target: f32,
    ) -> Element<'a, Msg> {
        let d = &self.cfg.general.panorama.design;
        let full = area.width >= s.w - 0.5 && area.height >= s.h - 0.5;
        // Mêmes bords que les autres pages ; en bas, la place des points.
        let edge = if full { d.padding + d.gap / 2.0 } else { 0.0 };
        let bottom = if full { edge.max(38.0) } else { 0.0 };
        let inner = Size::new(
            (area.width - 2.0 * edge).max(1.0),
            (area.height - edge - bottom).max(1.0),
        );
        let pen = self.panorama_perf_pen(area);
        let body = if self.panorama.perf.editing {
            self.panorama_perf_edit(inner, target, pen)
        } else {
            self.panorama_perf_blocks(s, inner, target, pen)
        };
        container(body)
            .padding(iced::Padding {
                top: edge,
                left: edge,
                right: edge,
                bottom,
            })
            .width(area.width)
            .height(area.height)
            .into()
    }

    /// Fond d'un bloc ; `press` : un appui ouvre le gestionnaire des tâches.
    pub(super) fn panorama_perf_panel<'a>(
        &self,
        content: Element<'a, Msg>,
        size: Size,
        padding: impl Into<iced::Padding>,
        press: Option<Msg>,
    ) -> Element<'a, Msg> {
        let d = &self.cfg.general.panorama.design;
        let (bg, fg, _) = self.panorama_palette();
        // Un graphique se lit mal sur une image : jamais tout à fait nu.
        let fill = 0.5 + 0.5 * d.card_opacity;
        let (radius, line) = (d.radius, d.border_opacity);
        button(content)
            .width(size.width)
            .height(size.height)
            .padding(padding)
            .clip(true)
            .on_press_maybe(press)
            .style(move |_, st| button::Style {
                background: Some(
                    if matches!(st, button::Status::Pressed) {
                        crate::ui::design::mix(fx::alpha(bg, fill), fx::alpha(fg, 0.3), 0.3)
                    } else {
                        fx::alpha(bg, fill)
                    }
                    .into(),
                ),
                border: Border {
                    radius: radius.into(),
                    width: if line > 0.0 { 1.0 } else { 0.0 },
                    color: fx::alpha(fg, line),
                },
                text_color: fg,
                ..Default::default()
            })
            .into()
    }

    /// Touche pleine de la page ; `main` : à l'accent.
    pub(super) fn panorama_wide_key<'a>(
        &self,
        face: impl Fn(Color) -> Element<'a, Msg>,
        size: (Length, Length),
        main: bool,
        press: Msg,
    ) -> Element<'a, Msg> {
        let (bg, fg, accent) = self.panorama_palette();
        let ink = if main {
            crate::ui::design::on_accent(accent, fg, bg)
        } else {
            fg
        };
        let radius = self.cfg.general.panorama.design.radius;
        let key = button(
            container(face(ink))
                .center_x(Length::Fill)
                .center_y(Length::Fill),
        )
        .width(size.0)
        .height(size.1)
        .padding(0)
        .on_press(press)
        .style(move |_, st| {
            let hot = matches!(st, button::Status::Hovered | button::Status::Pressed);
            button::Style {
                background: Some(
                    if main {
                        accent
                    } else {
                        crate::ui::design::mix(
                            fx::alpha(bg, 0.6),
                            fx::alpha(fg, 0.6),
                            if hot { 0.3 } else { 0.1 },
                        )
                    }
                    .into(),
                ),
                border: Border {
                    radius: radius.into(),
                    width: if main { 0.0 } else { 1.0 },
                    color: fx::alpha(fg, 0.2),
                },
                text_color: ink,
                ..Default::default()
            }
        });
        self.panorama_feedback(key)
    }

    fn panorama_perf_blocks<'a>(
        &'a self,
        s: &Surf,
        area: Size,
        target: f32,
        pen: Pen,
    ) -> Element<'a, Msg> {
        let Some(r) = &self.panorama.perf.reading else {
            return container(pen.text(crate::i18n::tr("Lecture…"), 28.0, pen.dim))
                .center_x(Length::Fill)
                .center_y(Length::Fill)
                .into();
        };
        let d = &self.cfg.general.panorama.design;
        let has = |id: &str| perf::shown(&d.indicators, id);
        let any = |ids: &[&str]| ids.iter().any(|id| has(id));
        let gap = d.gap.max(4.0);
        let u = pen.u;

        // Blocs montrés, chacun avec sa largeur minimale et sa part du reste.
        let mut wants: Vec<Want<Block>> = Vec::new();
        for (block, curve, ids) in [
            (Block::Cpu, "cpu_hist", ["cpu", "cpu_temp", "load"]),
            (Block::Gpu, "gpu_hist", ["gpu", "gpu_temp", "vram"]),
            (Block::Net, "net_hist", ["net", "net_up", "net_up"]),
        ] {
            if (block == Block::Gpu && !self.panorama.perf.gpu_seen) || !(has(curve) || any(&ids)) {
                continue;
            }
            wants.push(if has(curve) {
                Want {
                    block,
                    min: 480.0 * u,
                    weight: 1.75,
                }
            } else {
                Want {
                    block,
                    min: 300.0 * u,
                    weight: 1.0,
                }
            });
        }
        if any(&["ram", "swap", "top"]) {
            wants.push(Want {
                block: Block::Mem,
                min: 300.0 * u,
                weight: 1.0,
            });
        }
        let disks: Vec<&Disk> = r
            .disks
            .iter()
            .filter(|d| has(&perf::disk_id(&d.point)))
            .collect();
        let storage = !disks.is_empty() || has("disk_io");
        let kperf = has("kperf") && crate::companion::perfmon_installed();
        if wants.is_empty() && !storage && !has("uptime") {
            return self.panorama_perf_empty(area, pen);
        }
        // Stockage, durée et touches partagent la dernière colonne ; seules,
        // les touches n'en prennent qu'une étroite.
        let key = (KEY * u).max(target);
        wants.push(if storage || has("uptime") {
            Want {
                block: Block::More,
                min: 300.0 * u,
                weight: if storage { 1.0 } else { 0.7 },
            }
        } else {
            Want {
                block: Block::More,
                min: key,
                weight: 0.0,
            }
        });

        let lines = perf::rows(&wants, area.width, gap);
        let height = ((area.height - gap * (lines.len() - 1) as f32) / lines.len() as f32).max(1.0);
        let still = self.panorama_motion().is_zero();
        let mut rank = 0;
        let mut page = column![].spacing(gap);
        for line in lines {
            let mut cells = row![].spacing(gap);
            for (block, width) in line {
                let size = Size::new(width, height);
                let open = |m: &str| Some(wrap(PMsg::TasksOpen(s.key.clone(), m.to_string())));
                let pad = PAD * u;
                let content = match block {
                    Block::Cpu | Block::Gpu | Block::Net => self.panorama_perf_panel(
                        self.panorama_perf_figure(self.panorama_perf_data(block, r), size, pen),
                        size,
                        pad,
                        match block {
                            Block::Cpu => open("cpu"),
                            Block::Gpu => open("gpu"),
                            // Le gestionnaire ne trie pas sur le réseau.
                            _ => None,
                        },
                    ),
                    Block::Mem => self.panorama_perf_panel(
                        self.panorama_perf_memory(r, size, pen),
                        size,
                        pad,
                        open("ram"),
                    ),
                    Block::Storage | Block::More => {
                        let mut col = column![].spacing(gap).width(width).height(height);
                        let mut left = height - key - gap;
                        let wide = storage || has("uptime");
                        if storage {
                            let time = (KEY * u).min(left * 0.4);
                            let h = if has("uptime") {
                                left - time - gap
                            } else {
                                left
                            };
                            col = col.push(self.panorama_perf_panel(
                                self.panorama_perf_storage(r, &disks, Size::new(width, h), pen),
                                Size::new(width, h),
                                pad,
                                open("disk"),
                            ));
                            left = time;
                        }
                        if has("uptime") {
                            col = col.push(self.panorama_perf_panel(
                                self.panorama_perf_uptime(r, Size::new(width, left), pen),
                                Size::new(width, left),
                                [0.0, pad],
                                None,
                            ));
                        }
                        let tune = |size| {
                            self.panorama_wide_key(
                                |ink| glyph("preferences-system-controls", 40.0 * u, ink),
                                size,
                                false,
                                wrap(PMsg::PerfEdit(true)),
                            )
                        };
                        col = if !wide {
                            // Colonne étroite : l'icône seule de KPerf.
                            if kperf {
                                col = col.push(self.panorama_wide_key(
                                    |ink| glyph("hyprdesk-activity", 44.0 * u, ink),
                                    (Length::Fill, Length::Fill),
                                    true,
                                    wrap(PMsg::PerfOpen),
                                ));
                            }
                            col.push(tune((Length::Fill, Length::Fill)))
                        } else if kperf {
                            col.push(
                                row![
                                    self.panorama_wide_key(
                                        |ink| pen
                                            .text(crate::i18n::tr("Ouvrir KPerf"), 24.0, ink)
                                            .font(pen.strong())
                                            .into(),
                                        (Length::Fill, Length::Fill),
                                        true,
                                        wrap(PMsg::PerfOpen),
                                    ),
                                    tune((key.into(), Length::Fill)),
                                ]
                                .spacing(gap)
                                .height(key),
                            )
                        } else {
                            col.push(tune((Length::Fill, key.into())))
                        };
                        col.into()
                    }
                };
                cells = cells.push(
                    container(entrance::wave(
                        content,
                        format!("perf:{block:?}"),
                        rank,
                        s.w >= s.h,
                        still,
                    ))
                    .width(width)
                    .height(height),
                );
                rank += 1;
            }
            page = page.push(cells);
        }
        page.into()
    }

    /// Tout est éteint : la page dit comment la remplir.
    fn panorama_perf_empty<'a>(&self, area: Size, pen: Pen) -> Element<'a, Msg> {
        let u = pen.u;
        self.panorama_perf_panel(
            container(
                column![
                    pen.text(
                        crate::i18n::tr("Rien à afficher pour l'instant"),
                        34.0,
                        pen.fg
                    )
                    .font(pen.strong()),
                    self.panorama_wide_key(
                        |ink| pen
                            .text(crate::i18n::tr("Choisir quoi afficher"), 24.0, ink)
                            .font(pen.strong())
                            .into(),
                        ((400.0 * u).into(), (88.0 * u).into()),
                        true,
                        wrap(PMsg::PerfEdit(true)),
                    ),
                ]
                .spacing(28.0 * u)
                .align_x(Alignment::Center),
            )
            .center_x(Length::Fill)
            .center_y(Length::Fill)
            .into(),
            area,
            PAD * u,
            None,
        )
    }

    /// Mesures du processeur, de la carte graphique ou du réseau.
    fn panorama_perf_data<'a>(&'a self, block: Block, r: &Reading) -> Figure<'a> {
        let list = &self.cfg.general.panorama.design.indicators;
        let has = |id: &str| perf::shown(list, id);
        let history = |id: &str| {
            has(&format!("{id}_hist"))
                .then(|| self.panorama.perf.history.get(id))
                .flatten()
        };
        let none = || "—".to_string();
        let percent = |v: Option<f32>| {
            (
                v.map_or(-1.0, |v| f64::from(v.round())),
                v.map_or_else(none, |v| format!("{v:.0}")),
                "%".to_string(),
            )
        };
        let temp = |v: Option<f32>| Stat {
            label: "Température",
            value: v.map_or(-1.0, |v| f64::from(v.round())),
            shown: v.map_or_else(none, |v| format!("{v:.0}")),
            unit: "°C".into(),
            share: None,
        };
        let peak = |h: Option<&VecDeque<f32>>| h.into_iter().flatten().copied().fold(0.0, f32::max);
        let mut stats = Vec::new();
        match block {
            Block::Cpu => {
                if has("cpu_temp") {
                    stats.push(temp(r.cpu_temp));
                }
                if has("load") {
                    stats.push(Stat {
                        label: "Charge",
                        value: f64::from(r.load),
                        shown: format!("{:.1}", r.load),
                        unit: format!("/ {}", r.threads),
                        share: Some((r.load / r.threads.max(1) as f32).min(1.0)),
                    });
                }
                let history = history("cpu");
                Figure {
                    block,
                    title: "Processeur",
                    hero: has("cpu").then(|| percent(Some(r.cpu))),
                    stats,
                    history,
                    scale: perf::percent_scale(peak(history)),
                    legend: percent_text,
                }
            }
            Block::Gpu => {
                if has("gpu_temp") {
                    stats.push(temp(r.gpu_temp));
                }
                if has("vram") {
                    let (used, total) = r.vram.unwrap_or_default();
                    let (n, u) = bytes_as(total, total);
                    stats.push(Stat {
                        label: "Mémoire",
                        value: used as f64,
                        shown: r.vram.map_or_else(none, |_| bytes_as(used, total).0),
                        unit: r
                            .vram
                            .map(|_| crate::tr!("sur {total}", total = format!("{n} {u}")))
                            .unwrap_or_default(),
                        share: r.vram.map(|_| share(used, total)),
                    });
                }
                let history = history("gpu");
                Figure {
                    block,
                    title: "Carte graphique",
                    hero: has("gpu").then(|| percent(r.gpu)),
                    stats,
                    history,
                    scale: perf::percent_scale(peak(history)),
                    legend: percent_text,
                }
            }
            _ => {
                if has("net_up") {
                    let (shown, unit) = rate(r.up);
                    stats.push(Stat {
                        label: "Envoi",
                        value: r.up,
                        shown,
                        unit,
                        share: None,
                    });
                }
                let history = history("net");
                let (shown, unit) = rate(r.down);
                Figure {
                    block,
                    title: "Réseau",
                    hero: has("net").then_some((r.down, shown, unit)),
                    stats,
                    history,
                    scale: perf::rate_scale(peak(history)),
                    legend: |v| rate_text(f64::from(v)),
                }
            }
        }
    }

    /// Bloc à courbe : le grand chiffre, ses mesures, puis la courbe ; sans
    /// elle, les chiffres grossissent pour prendre la place.
    fn panorama_perf_figure<'a>(&self, f: Figure<'a>, size: Size, pen: Pen) -> Element<'a, Msg> {
        let (bg, _, accent) = self.panorama_palette();
        let color = tint(f.block, bg, accent);
        // Cotes de la maquette : le bloc, marges et titre ôtés.
        let w = size.width / pen.u - 2.0 * PAD;
        let h = size.height / pen.u - 2.0 * PAD - TITLE - GAP;
        let mut stats = f.stats;
        let has_hero = f.hero.is_some();
        // Hauteur des chiffres, selon qu'ils tiennent côte à côte ou non.
        let top = |stats: usize| -> (f32, bool) {
            let beside = stats > 0 && w >= 700.0;
            let hero = if has_hero { HERO_LINE } else { 0.0 };
            let line = if stats > 0 { STAT_LINE } else { 0.0 };
            if beside {
                (hero.max(line), true)
            } else {
                (hero + line, false)
            }
        };
        let room = |top: f32| h - top - if top > 0.0 { GAP } else { 0.0 } - AXIS;
        // Bloc bas : les mesures secondaires laissent leur place à la courbe.
        if f.history.is_some() && room(top(stats.len()).0) < 80.0 && has_hero {
            stats.clear();
        }
        let (top_h, beside) = top(stats.len());
        let chart_h = room(top_h);
        let chart = f.history.filter(|_| chart_h >= 60.0);

        let title = pen.title(crate::i18n::tr(f.title).to_string(), color);
        let mut col = column![title].spacing(GAP * pen.u);
        if let Some(samples) = chart {
            if top_h > 0.0 {
                let hero = f.hero.map(|x| pen.figure(x, HERO, 44.0, HERO_LINE * pen.u));
                let n = stats.len();
                let line = (n > 0).then(|| {
                    let cells = stats
                        .iter()
                        .map(|s| self.panorama_perf_stat(s, 38.0, color, pen));
                    row(cells)
                        .spacing(20.0 * pen.u)
                        .width(if beside {
                            Length::Fixed((n as f32 * 232.0 - 20.0) * pen.u)
                        } else {
                            Length::Fill
                        })
                        .height(STAT_LINE * pen.u)
                });
                col = col.push(if beside {
                    Element::from(
                        row![]
                            .push(hero)
                            .push(Space::new().width(Length::Fill))
                            .push(line)
                            .align_y(Alignment::Center)
                            .height(top_h * pen.u),
                    )
                } else {
                    column![].push(hero).push(line).height(top_h * pen.u).into()
                });
            }
            col = col.push(
                canvas::Canvas::new(Curve {
                    samples: samples.clone(),
                    limit: self.cfg.general.panorama.design.history_seconds as usize,
                    phase: self.panorama_perf_phase(),
                    scale: f.scale,
                    legend: f.legend,
                    tint: color,
                    bg,
                    pen,
                })
                .width(Length::Fill)
                .height((chart_h + AXIS) * pen.u),
            );
        } else {
            let n = stats.len() as f32 + if has_hero { 1.0 } else { 0.0 };
            let each = h / n.max(1.0);
            let hero = (w / 2.9).min(each * 0.75).clamp(60.0, 220.0);
            let other = if has_hero {
                hero * 0.42
            } else {
                (w / 4.0).min(each * 0.45)
            }
            .clamp(34.0, 128.0);
            let mut figures = column![Space::new().height(Length::Fill)];
            if let Some(x) = f.hero {
                figures = figures
                    .push(pen.figure(x, hero, (hero * 0.4).max(26.0), hero * 1.2 * pen.u))
                    .push(Space::new().height(Length::Fill));
            }
            for s in &stats {
                figures = figures
                    .push(self.panorama_perf_stat(s, other, color, pen))
                    .push(Space::new().height(Length::Fill));
            }
            col = col.push(figures.height(Length::Fill));
        }
        col.width(Length::Fill).height(Length::Fill).into()
    }

    /// Avancée des courbes vers le relevé suivant (0 à 1).
    fn panorama_perf_phase(&self) -> f32 {
        self.panorama.perf.at.map_or(1.0, |t| {
            (t.elapsed().as_secs_f32() / TICK.as_secs_f32()).min(1.0)
        })
    }

    fn panorama_perf_stat<'a>(
        &self,
        s: &Stat,
        size: f32,
        tint: Color,
        pen: Pen,
    ) -> Element<'a, Msg> {
        let mut col = column![
            pen.text(crate::i18n::tr(s.label), 20.0, pen.dim),
            pen.figure(
                (s.value, s.shown.clone(), s.unit.clone()),
                size,
                (size * 0.45).clamp(20.0, 40.0),
                size * 1.2 * pen.u,
            ),
        ]
        .width(Length::Fill);
        if let Some(v) = s.share {
            col = col
                .push(Space::new().height(8.0 * pen.u))
                .push(pen.meter(v, 10.0, tint));
        }
        col.into()
    }

    fn panorama_perf_memory<'a>(&self, r: &'a Reading, size: Size, pen: Pen) -> Element<'a, Msg> {
        let (bg, _, accent) = self.panorama_palette();
        let color = tint(Block::Mem, bg, accent);
        let has = |id: &str| perf::shown(&self.cfg.general.panorama.design.indicators, id);
        let w = size.width / pen.u - 2.0 * PAD;
        let mut left = size.height / pen.u - 2.0 * PAD - TITLE - GAP;
        let mut top = has("top") && !r.top.is_empty();
        // Bloc trop bas pour la liste : la mémoire d'abord.
        if top && has("ram") && left < 330.0 {
            top = false;
        }
        let mut figures = column![].spacing(GAP * pen.u);
        if has("ram") {
            let (used, total) = r.ram;
            let (n, u) = bytes_as(total, total);
            let of = crate::tr!("sur {total}", total = format!("{n} {u}"));
            let px = if top {
                84.0
            } else {
                (w / 3.0).min(left * 0.45).clamp(60.0, 200.0)
            };
            let line = px * 1.15;
            // Le total à côté du chiffre s'il y tient, sinon dessous.
            let beside = w >= px * 2.3 + of.chars().count() as f32 * 15.0;
            let shown = bytes_as(used, total).0;
            let of_text = |s: String| pen.text(s, 26.0, pen.dim);
            if beside {
                figures =
                    figures.push(pen.figure((used as f64, shown, of), px, 26.0, line * pen.u));
                left -= line + GAP;
            } else {
                figures = figures.push(column![
                    pen.figure((used as f64, shown, String::new()), px, 26.0, line * pen.u),
                    of_text(of),
                ]);
                left -= line + 34.0 + GAP;
            }
            figures = figures.push(pen.meter(share(used, total), 20.0, color));
            left -= 20.0 + GAP;
        }
        if has("swap") {
            let (used, total) = r.swap;
            figures = figures.push(
                column![
                    self.panorama_perf_line(
                        crate::i18n::tr("Swap").to_string(),
                        if total == 0 {
                            crate::i18n::tr("aucun").to_string()
                        } else {
                            part_text(used, total)
                        },
                        pen
                    ),
                    pen.meter(share(used, total), 14.0, color),
                ]
                .spacing(10.0 * pen.u),
            );
            left -= 30.0 + 10.0 + 14.0 + GAP;
        }
        let mut col =
            column![pen.title(crate::i18n::tr("Mémoire").to_string(), color),].spacing(GAP * pen.u);
        if !top {
            return col.push(container(figures).center_y(Length::Fill)).into();
        }
        if has("ram") || has("swap") {
            col = col.push(figures);
        }
        // Autant de programmes qu'il en tient, des lignes d'égale hauteur.
        let head = 26.0 + GAP;
        let n = (((left - head) / 46.0).floor().max(1.0) as usize).min(r.top.len());
        let mut list = column![];
        for (name, mem) in r.top.iter().take(n) {
            let (v, u) = bytes_as(*mem, *mem);
            list = list.push(rule(pen)).push(
                container(self.panorama_perf_line(name.clone(), format!("{v} {u}"), pen))
                    .center_y(Length::Fill)
                    .max_height(80.0 * pen.u),
            );
        }
        col.push(pen.text(crate::i18n::tr("Les plus gourmands"), 20.0, pen.dim))
            .push(list.height(Length::Fill))
            .into()
    }

    /// Un nom à gauche, sa valeur à droite ; le nom cède s'il est trop long.
    fn panorama_perf_line<'a>(&self, name: String, value: String, pen: Pen) -> Element<'a, Msg> {
        row![
            container(pen.text(name, 22.0, pen.fg))
                .width(Length::Fill)
                .clip(true),
            pen.text(value, 22.0, pen.dim),
        ]
        .spacing(12.0 * pen.u)
        .align_y(Alignment::Center)
        .into()
    }

    fn panorama_perf_storage<'a>(
        &self,
        r: &Reading,
        disks: &[&Disk],
        size: Size,
        pen: Pen,
    ) -> Element<'a, Msg> {
        let (bg, _, accent) = self.panorama_palette();
        let color = tint(Block::Storage, bg, accent);
        let io = perf::shown(&self.cfg.general.panorama.design.indicators, "disk_io");
        // Les disques qui tiennent ; le reste se compte.
        let line = 30.0 + 10.0 + 14.0 + 14.0;
        let left = size.height / pen.u - 2.0 * PAD - TITLE - if io { 44.0 } else { 0.0 };
        let fit = (left / line).floor().max(1.0) as usize;
        let shown = if disks.len() > fit {
            fit.saturating_sub(1).max(1)
        } else {
            disks.len()
        };
        let mut col = column![pen.title(crate::i18n::tr("Stockage").to_string(), color)];
        for d in &disks[..shown] {
            col = col.push(Space::new().height(Length::Fill)).push(
                column![
                    self.panorama_perf_line(
                        perf::disk_name(&d.point),
                        part_text(d.used, d.total),
                        pen
                    ),
                    pen.meter(share(d.used, d.total), 14.0, color),
                ]
                .spacing(10.0 * pen.u),
            );
        }
        if shown < disks.len() {
            let n = disks.len() - shown;
            col = col.push(Space::new().height(Length::Fill)).push(pen.text(
                crate::tr!("et {n} de plus dans KPerf", n = n.to_string()),
                20.0,
                pen.dim,
            ));
        }
        if io {
            col = col
                .push(Space::new().height(Length::Fill))
                .push(self.panorama_perf_line(
                    crate::i18n::tr("Activité").to_string(),
                    rate_text(r.disk_io),
                    pen,
                ));
        }
        col.height(Length::Fill).into()
    }

    fn panorama_perf_uptime<'a>(&self, r: &Reading, size: Size, pen: Pen) -> Element<'a, Msg> {
        let label = pen.text(crate::i18n::tr("Allumé depuis"), 22.0, pen.dim);
        let value = pen
            .text(uptime_text(r.uptime), 28.0, pen.fg)
            .font(pen.strong());
        // Haut et vide autour : l'un sous l'autre, en plus grand.
        if size.height > 200.0 * pen.u {
            return container(
                column![
                    label,
                    value.size(pen.px((size.width / pen.u / 6.0).clamp(28.0, 90.0)))
                ]
                .spacing(8.0 * pen.u),
            )
            .center_y(Length::Fill)
            .into();
        }
        row![label, Space::new().width(Length::Fill), value]
            .align_y(Alignment::Center)
            .height(Length::Fill)
            .into()
    }

    /// Choix des indicateurs : une colonne par bloc, un interrupteur par ligne.
    fn panorama_perf_edit<'a>(&'a self, area: Size, target: f32, pen: Pen) -> Element<'a, Msg> {
        let (bg, fg, accent) = self.panorama_palette();
        let gap = self.cfg.general.panorama.design.gap.max(4.0);
        let u = pen.u;
        let head_h = (80.0 * u).max(target);
        let key = |label: &'static str, main: bool, m: PMsg| {
            self.panorama_wide_key(
                move |ink| {
                    pen.text(crate::i18n::tr(label), 24.0, ink)
                        .font(pen.strong())
                        .into()
                },
                ((220.0 * u).into(), head_h.into()),
                main,
                wrap(m),
            )
        };
        let head = row![
            container(
                pen.text(crate::i18n::tr("Choisir quoi afficher"), 34.0, fg)
                    .wrapping(text::Wrapping::Word)
                    .font(pen.strong())
            )
            .width(Length::Fill)
            .clip(true),
            key("Réinitialiser", false, PMsg::PerfReset),
            key("Terminé", true, PMsg::PerfEdit(false)),
        ]
        .spacing(gap)
        .align_y(Alignment::Center)
        .height(head_h);

        let groups: Vec<_> = perf::GROUPS
            .iter()
            // Sans carte graphique lisible, son bloc ne servirait à rien.
            .filter(|(b, _, _)| *b != Block::Gpu || self.panorama.perf.gpu_seen)
            .map(|(b, label, items)| (*b, *label, self.panorama_perf_choices(*b, items)))
            .filter(|(_, _, items)| !items.is_empty())
            .collect();
        let wants: Vec<Want<usize>> = (0..groups.len())
            .map(|i| Want {
                block: i,
                min: 290.0 * u,
                weight: 1.0,
            })
            .collect();
        let lines = perf::rows(&wants, area.width, gap);
        let pad = PAD * u;
        let title = TITLE * u + 0.8 * GAP * u;
        // Une seule rangée : elle remplit l'écran, ses lignes au large.
        let tall = area.height - head_h - gap;
        let most = groups.iter().map(|g| g.2.len()).max().unwrap_or(1).max(1);
        let line_h = if lines.len() == 1 {
            ((tall - 2.0 * pad - title) / most as f32).clamp(target, (108.0 * u).max(target))
        } else {
            target
        };
        let mut page = column![].spacing(gap);
        for line in &lines {
            let height = if lines.len() == 1 {
                tall
            } else {
                let most = line.iter().map(|(i, _)| groups[*i].2.len()).max();
                2.0 * pad + title + line_h * most.unwrap_or(1) as f32
            };
            let mut cells = row![].spacing(gap);
            for (i, width) in line {
                let (block, label, items) = &groups[*i];
                let list =
                    column(items.iter().map(|(id, name)| {
                        self.panorama_perf_switch(id, name.clone(), line_h, pen)
                    }));
                cells = cells.push(
                    self.panorama_perf_panel(
                        column![
                            container(pen.title(
                                crate::i18n::tr(label).to_string(),
                                tint(*block, bg, accent)
                            ))
                            .height(title),
                            // Beaucoup de disques : la colonne défile.
                            scrollable(list).height(Length::Fill).direction(
                                scrollable::Direction::Vertical(
                                    scrollable::Scrollbar::new()
                                        .width(4)
                                        .scroller_width(4)
                                        .spacing(8),
                                )
                            ),
                        ]
                        .into(),
                        Size::new(*width, height),
                        pad,
                        None,
                    ),
                );
            }
            page = page.push(cells);
        }
        let page: Element<'a, Msg> = if lines.len() == 1 {
            page.into()
        } else {
            scrollable(page).height(Length::Fill).into()
        };
        column![head, page].spacing(gap).into()
    }

    /// Interrupteur aux couleurs du Panorama.
    pub(super) fn panorama_switch<'a>(
        &self,
        on: bool,
        height: f32,
        f: impl Fn(bool) -> Msg + 'a,
    ) -> Element<'a, Msg> {
        let (bg, fg, accent) = self.panorama_palette();
        wonderful_iced::switch(on)
            .height(height.max(26.0))
            .on_toggle(f)
            .style(move |_| wonderful_iced::switch::Style {
                track_off: fx::alpha(fg, 0.25),
                track_on: accent,
                knob_off: fg,
                knob_on: crate::ui::design::on_accent(accent, fg, bg),
                focus: accent,
            })
            .into()
    }

    /// Ligne d'un indicateur : toute la ligne bascule l'interrupteur.
    fn panorama_perf_switch<'a>(
        &self,
        id: &str,
        name: String,
        height: f32,
        pen: Pen,
    ) -> Element<'a, Msg> {
        let fg = pen.fg;
        let on = perf::shown(&self.cfg.general.panorama.design.indicators, id);
        let toggle = wrap(PMsg::PerfToggle(id.to_string()));
        let press = toggle.clone();
        let knob = self.panorama_switch(on, 40.0 * pen.u, move |_| toggle.clone());
        column![
            rule(pen),
            row![
                button(
                    container(pen.text(name, 22.0, fg).wrapping(text::Wrapping::Word))
                        .center_y(Length::Fill)
                        .clip(true)
                )
                .width(Length::Fill)
                .height(Length::Fill)
                .padding(0)
                .on_press(press)
                .style(|_, _| button::Style::default()),
                touch::reach(knob, height - 1.0),
            ]
            .spacing(12.0 * pen.u)
            .align_y(Alignment::Center)
            .height(height - 1.0),
        ]
        .into()
    }
}

fn percent_text(v: f32) -> String {
    if v.fract().abs() < 0.05 {
        format!("{v:.0} %")
    } else {
        format!("{v:.1} %")
    }
}

/// Filet entre deux lignes.
fn rule<'a>(pen: Pen) -> Element<'a, Msg> {
    let c = fx::alpha(pen.fg, 0.16);
    container(Space::new())
        .width(Length::Fill)
        .height(1.0)
        .style(move |_| container::Style {
            background: Some(c.into()),
            ..Default::default()
        })
        .into()
}

fn glyph<'a>(name: &str, size: f32, ink: Color) -> Element<'a, Msg> {
    crate::ui::icons::glyph(name, size, ink).unwrap_or_else(|| Space::new().into())
}

/// Courbe d'un bloc : repères à gauche, temps dessous. Sous le doigt ou la
/// souris, la valeur et son heure.
struct Curve {
    samples: VecDeque<f32>,
    limit: usize,
    phase: f32,
    scale: f32,
    legend: fn(f32) -> String,
    tint: Color,
    bg: Color,
    pen: Pen,
}

/// Relevé le plus proche de l'abscisse `x` : son rang depuis le plus récent.
fn sample_at(x: f32, width: f32, limit: usize, n: usize) -> Option<usize> {
    if n == 0 || width <= 0.0 {
        return None;
    }
    let step = width / limit.max(2) as f32;
    let back = ((width - x.clamp(0.0, width)) / step).round() as usize;
    (back < n).then_some(back)
}

impl Curve {
    fn label(
        &self,
        f: &mut canvas::Frame,
        s: String,
        at: Point,
        size: f32,
        right: bool,
        plate: bool,
    ) {
        let px = self.pen.px(size);
        if plate {
            // Le repère reste lisible quand la courbe passe dessous.
            let w = s.chars().count() as f32 * px * 0.58 + 6.0;
            f.fill_rectangle(
                Point::new(at.x, at.y - px * 0.15),
                Size::new(w, px * 1.5),
                fx::alpha(self.bg, 0.8),
            );
        }
        f.fill_text(canvas::Text {
            content: s,
            position: at,
            color: self.pen.dim,
            size: px.into(),
            font: self.pen.font,
            align_x: if right {
                iced::alignment::Horizontal::Right.into()
            } else {
                iced::alignment::Horizontal::Left.into()
            },
            ..Default::default()
        });
    }
}

impl canvas::Program<Msg> for Curve {
    type State = bool;

    /// Le repère suit le pointeur, même quand la page ne défile pas.
    fn update(
        &self,
        over: &mut bool,
        event: &iced::Event,
        b: Rectangle,
        cursor: iced::mouse::Cursor,
    ) -> Option<canvas::Action<Msg>> {
        if !matches!(event, iced::Event::Mouse(_) | iced::Event::Touch(_)) {
            return None;
        }
        let now = cursor.is_over(b);
        let was = std::mem::replace(over, now);
        (now || was).then(canvas::Action::request_redraw)
    }

    fn draw(
        &self,
        _: &bool,
        renderer: &iced::Renderer,
        _: &iced::Theme,
        b: Rectangle,
        cursor: iced::mouse::Cursor,
    ) -> Vec<canvas::Geometry> {
        let mut f = canvas::Frame::new(renderer, b.size());
        let u = self.pen.u;
        let (w, h) = (b.width, (b.height - AXIS * u).max(1.0));
        let y = |v: f32| h - 2.0 - (v / self.scale).clamp(0.0, 1.0) * (h - 4.0);
        for at in [2.0, h / 2.0, h - 2.0] {
            f.stroke(
                &Path::line(Point::new(0.0, at), Point::new(w, at)),
                Stroke::default()
                    .with_color(fx::alpha(self.pen.fg, 0.18))
                    .with_width(1.0),
            );
        }
        let n = self.samples.len();
        let step = w / self.limit.max(2) as f32;
        // Un relevé de retard : la tête glisse vers le dernier, sans saut.
        let mut pts: Vec<Point> = Vec::with_capacity(n);
        if n >= 2 {
            for (j, v) in self.samples.iter().take(n - 1).enumerate() {
                let x = w - ((n - 2 - j) as f32 + self.phase) * step;
                pts.push(Point::new(x, y(*v)));
            }
            let (a, z) = (self.samples[n - 2], self.samples[n - 1]);
            pts.push(Point::new(w, y(a + (z - a) * self.phase)));
        } else if let Some(v) = self.samples.front() {
            pts.push(Point::new(w, y(*v)));
        }
        if let (Some(first), Some(last)) = (pts.first().copied(), pts.last().copied()) {
            let clip = Rectangle::new(Point::ORIGIN, Size::new(w + 8.0, h));
            f.with_clip(clip, |f| {
                let fill = Path::new(|p| {
                    p.move_to(Point::new(first.x, h - 2.0));
                    pts.iter().for_each(|q| p.line_to(*q));
                    p.line_to(Point::new(last.x, h - 2.0));
                    p.close();
                });
                f.fill(&fill, fx::alpha(self.tint, 0.16));
                let trace = Path::new(|p| {
                    p.move_to(first);
                    pts.iter().skip(1).for_each(|q| p.line_to(*q));
                });
                f.stroke(
                    &trace,
                    Stroke {
                        style: self.tint.into(),
                        width: 2.5,
                        line_join: canvas::LineJoin::Round,
                        line_cap: canvas::LineCap::Round,
                        ..Stroke::default()
                    },
                );
            });
            let head = Point::new(last.x - 7.0, last.y);
            f.fill(&Path::circle(head, 8.0), self.bg);
            f.fill(&Path::circle(head, 6.0), self.tint);
        }
        self.label(
            &mut f,
            (self.legend)(self.scale),
            Point::new(0.0, 6.0),
            18.0,
            false,
            true,
        );
        self.label(
            &mut f,
            (self.legend)(self.scale / 2.0),
            Point::new(0.0, h / 2.0 + 4.0),
            18.0,
            false,
            true,
        );
        let below = h + 6.0 * u;
        self.label(
            &mut f,
            crate::tr!("il y a {n} s", n = self.limit.to_string()),
            Point::new(0.0, below),
            18.0,
            false,
            false,
        );
        self.label(
            &mut f,
            crate::i18n::tr("maintenant").to_string(),
            Point::new(w, below),
            18.0,
            true,
            false,
        );
        if let Some(back) = cursor
            .position_in(b)
            .and_then(|p| sample_at(p.x, w, self.limit, n))
        {
            self.probe(&mut f, back, Size::new(w, h), step, y);
        }
        vec![f.into_geometry()]
    }
}

impl Curve {
    /// Valeur relevée il y a `back` secondes : un trait et une étiquette.
    fn probe(
        &self,
        f: &mut canvas::Frame,
        back: usize,
        size: Size,
        step: f32,
        y: impl Fn(f32) -> f32,
    ) {
        let Some(v) = self.samples.iter().rev().nth(back) else {
            return;
        };
        let u = self.pen.u;
        let x = size.width - back as f32 * step;
        f.stroke(
            &Path::line(Point::new(x, 2.0), Point::new(x, size.height - 2.0)),
            Stroke::default()
                .with_color(fx::alpha(self.pen.fg, 0.6))
                .with_width(1.0),
        );
        f.fill(&Path::circle(Point::new(x, y(*v)), 5.0), self.pen.fg);
        let (w, h) = (170.0 * u, 76.0 * u);
        let left = if x + 16.0 * u + w > size.width {
            x - 16.0 * u - w
        } else {
            x + 16.0 * u
        }
        .max(0.0);
        let plate = Path::rounded_rectangle(
            Point::new(left, 12.0 * u),
            Size::new(w, h),
            (12.0 * u).into(),
        );
        f.fill(&plate, self.bg);
        f.stroke(
            &plate,
            Stroke::default()
                .with_color(fx::alpha(self.pen.fg, 0.3))
                .with_width(1.0),
        );
        for (s, size, top, c) in [
            ((self.legend)(*v), 28.0, 20.0, self.pen.fg),
            (
                if back == 0 {
                    crate::i18n::tr("maintenant").to_string()
                } else {
                    crate::tr!("il y a {n} s", n = back.to_string())
                },
                18.0,
                56.0,
                self.pen.dim,
            ),
        ] {
            f.fill_text(canvas::Text {
                content: s,
                position: Point::new(left + 14.0 * u, top * u),
                color: c,
                size: self.pen.px(size).into(),
                font: self.pen.font,
                ..Default::default()
            });
        }
    }
}

/// Disques montés, pour les Réglages.
pub(in crate::ui) fn disks_task() -> Task<Msg> {
    Task::perform(
        async {
            tokio::task::spawn_blocking(perf::mounted)
                .await
                .unwrap_or_default()
        },
        |d| wrap(PMsg::PerfDisks(d.into_iter().map(|d| d.point).collect())),
    )
}

/// Relevé d'essai : aperçus isolés.
pub(in crate::ui) fn demo(app: &mut App) {
    const GIB: u64 = 1 << 30;
    let wave = |base: f32, swing: f32| -> VecDeque<f32> {
        (0..62)
            .map(|n| base + ((n as f32 * 0.31).sin() + (n as f32 * 0.13).cos()) * swing)
            .collect()
    };
    let p = &mut app.panorama.perf;
    p.push(
        Reading {
            cpu: 12.0,
            cpu_temp: Some(47.0),
            load: 1.3,
            threads: 16,
            gpu: Some(35.0),
            gpu_temp: Some(45.0),
            vram: Some((1288 << 20, 8 * GIB)),
            down: 3.2 * 1024.0 * 1024.0,
            up: 410.0 * 1024.0,
            ram: (13 * GIB, 32 * GIB),
            swap: (GIB / 3, 8 * GIB),
            disks: [
                ("/", 1000, 1800),
                ("/run/media/demo/Photos", 525, 916),
                ("/run/media/demo/Archives", 3500, 9100),
            ]
            .map(|(point, used, total)| Disk {
                point: point.into(),
                used: used * GIB,
                total: total * GIB,
            })
            .into(),
            disk_io: 12.0 * 1024.0 * 1024.0,
            uptime: 30 * 3600,
            top: [
                ("Firefox", 4300),
                ("LYRA", 2600),
                ("KFiles", 1100),
                ("Kinesis", 900),
                ("KTerm", 620),
                ("KPerf", 240),
            ]
            .map(|(n, mib)| (n.to_string(), mib << 20))
            .into(),
        },
        60,
    );
    p.history = [
        ("cpu", wave(10.0, 3.5)),
        ("gpu", wave(38.0, 6.0)),
        ("net", wave(5.0 * 1024.0 * 1024.0, 2.2 * 1024.0 * 1024.0)),
    ]
    .into();
    p.at = Some(std::time::Instant::now() - Duration::from_secs(1));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tailles_et_debits() {
        const G: u64 = 1 << 30;
        assert_eq!(bytes_as(15 * G + G / 10, 30 * G).0, "15.1");
        // La part se lit dans l'unité du total.
        assert_eq!(bytes_as(1000 * G, 1800 * G).0, "1.0");
        assert_eq!(bytes_as(525 * G, 916 * G).0, "525");
        assert_eq!(bytes_as(600 << 20, 600 << 20).0, "600");
        assert_eq!(rate(0.0).0, "0");
        assert_eq!(rate(410.0 * KIB).0, "410");
        assert_eq!(rate(3.2 * KIB * KIB).0, "3.2");
        assert_eq!(rate(48.0 * KIB * KIB).0, "48");
        assert_eq!(share(1, 0), 0.0);
        assert_eq!(percent_text(12.5), "12.5 %");
        assert_eq!(percent_text(25.0), "25 %");
        assert_eq!(uptime_text(3 * 3600 + 24 * 60), "3 h 24");
    }

    #[test]
    fn releve_sous_le_doigt() {
        assert_eq!(sample_at(600.0, 600.0, 60, 62), Some(0));
        assert_eq!(sample_at(0.0, 600.0, 60, 62), Some(60));
        assert_eq!(sample_at(302.0, 600.0, 60, 62), Some(30));
        assert_eq!(sample_at(0.0, 600.0, 60, 10), None, "pas encore relevé");
        assert_eq!(sample_at(0.0, 600.0, 60, 0), None);
    }

    fn app() -> App {
        let (mut app, _) = App::boot_with(
            std::path::PathBuf::from("/tmp/hyprdesk-panorama-perf-tests/config.lua"),
            true,
        );
        demo(&mut app);
        app
    }

    /// Chaque sélection se dessine à toutes les tailles, sans planter.
    #[test]
    fn toutes_les_selections_se_dessinent() {
        let mut app = app();
        let all = perf::GROUPS
            .iter()
            .flat_map(|(_, _, i)| i.iter().map(|(id, _)| *id))
            .collect::<Vec<_>>()
            .join(",");
        let no_disks = ["/", "/run/media/demo/Photos", "/run/media/demo/Archives"]
            .map(|d| format!("-{}", perf::disk_id(d)))
            .join(",");
        for list in [
            perf::DEFAULT.to_string(),
            all.clone(),
            format!("{all},{no_disks}"),
            no_disks,
            "cpu".into(),
            "gpu_hist,net_up,swap".into(),
            String::new(),
        ] {
            std::sync::Arc::make_mut(&mut app.cfg)
                .general
                .panorama
                .design
                .indicators = list;
            for editing in [false, true] {
                app.panorama.perf.editing = editing;
                for (w, h) in [
                    (2560.0, 720.0),
                    (720.0, 2560.0),
                    (1280.0, 400.0),
                    (840.0, 720.0),
                    (300.0, 300.0),
                ] {
                    let s = Surf {
                        id: iced::window::Id::unique(),
                        key: "DP-9".into(),
                        w,
                        h,
                        ppm: None,
                    };
                    let _ = app.panorama_perf(&s, Size::new(w, h), 60.0);
                    let _ = app.panorama_perf(&s, Size::new(w / 2.0, h / 2.0), 60.0);
                }
            }
        }
    }

    #[test]
    fn le_choix_s_ouvre_et_se_garde() {
        let mut app = app();
        let _ = app.panorama_update(PMsg::PerfEdit(true));
        assert!(app.panorama.perf.editing);
        let list = |a: &App| a.panorama_cfg().design.indicators;
        let _ = app.panorama_update(PMsg::PerfToggle("net".into()));
        assert!(perf::shown(&list(&app), "net"));
        let _ = app.panorama_update(PMsg::PerfToggle(perf::disk_id("/")));
        assert!(!perf::shown(&list(&app), "disk:/"));
        // Retiré, le disque se propose toujours.
        assert!(app.panorama_perf_disks().contains(&"/".to_string()));
        let _ = app.panorama_update(PMsg::PerfReset);
        assert_eq!(list(&app), perf::DEFAULT);
        let _ = app.panorama_update(PMsg::PerfEdit(false));
        assert!(!app.panorama.perf.editing);
    }
}
