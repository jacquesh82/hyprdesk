//! Profil Système : l'état des mises à jour, lisible de loin, et les paquets —
//! en attente, ou les derniers mis à jour quand il n'y a rien à faire.

use iced::widget::{Space, column, container, row, scrollable, text};
use iced::{Alignment, Border, Element, Length, Size};

use super::perf::Pen;
use super::{App, Msg, PMsg, drag, fx, wrap};
use crate::updates::Snapshot;

/// Hauteur d'une ligne de paquet, de l'en-tête d'un groupe (maquette).
const LINE: f32 = 66.0;
const HEAD: f32 = 52.0;

/// Colonnes de la liste : une par tranche de 360 px de maquette, trois au plus.
fn list_columns(w: f32, u: f32) -> usize {
    ((w / (360.0 * u)).floor() as usize).clamp(1, 3)
}

/// « nom 1.2-1 -> 1.3-1 » : le nom, puis les versions.
fn package(p: &str) -> (String, String) {
    match p.split_once(' ') {
        Some((n, v)) => (n.to_string(), v.replace(" -> ", " → ")),
        None => (p.to_string(), String::new()),
    }
}

impl App {
    /// Mises à jour du profil Système : l'état et ses touches d'un côté, les
    /// paquets de l'autre ; l'un sous l'autre en portrait.
    pub(super) fn panorama_updates<'a>(&'a self, size: Size, target: f32) -> Element<'a, Msg> {
        let gap = self.cfg.general.panorama.design.gap;
        let u = self.panorama.updates.as_ref();
        let pending = u.is_some_and(|u| u.sources.iter().any(|s| !s.1.is_empty()));
        let recent = u.is_some_and(|u| !u.recent.is_empty());
        let wide = size.width > size.height * 1.2;
        // Cotes de la maquette : l'écran entier en hauteur, ou une colonne.
        let pen = self.panorama_perf_pen(if wide {
            Size::new(size.width, size.height * 1.05)
        } else {
            Size::new(size.width, size.width)
        });
        if !pending && !recent {
            return self.panorama_updates_state(size, target, pen);
        }
        if wide {
            let w = (size.width * 0.34).clamp(360.0 * pen.u, 660.0 * pen.u);
            row![
                self.panorama_updates_state(Size::new(w, size.height), target, pen),
                self.panorama_updates_list(
                    Size::new((size.width - w - gap).max(1.0), size.height),
                    pending,
                    pen
                ),
            ]
            .spacing(gap)
            .into()
        } else {
            let h = (size.height * 0.48).min(760.0 * pen.u);
            column![
                self.panorama_updates_state(Size::new(size.width, h), target, pen),
                self.panorama_updates_list(
                    Size::new(size.width, (size.height - h - gap).max(1.0)),
                    pending,
                    pen
                ),
            ]
            .spacing(gap)
            .into()
        }
    }

    /// Où en sont les mises à jour, et de quoi les lancer.
    fn panorama_updates_state<'a>(&'a self, size: Size, target: f32, pen: Pen) -> Element<'a, Msg> {
        let (_, fg, accent) = self.panorama_palette();
        let gap = self.cfg.general.panorama.design.gap;
        let u = pen.u;
        let s = self.panorama.updates.as_ref();
        let state = s.map_or("checking", |s| s.state.as_str());
        let sources = s.map(|s| s.sources.as_slice()).unwrap_or_default();
        let total: usize = sources.iter().map(|s| s.1.len()).sum();
        let busy = matches!(state, "checking" | "running");
        let warn = crate::ui::tone::warning();

        let (icon, tint) = match state {
            "failed" => ("dialog-warning", warn),
            _ if busy => ("view-refresh", accent),
            _ if total == 0 => ("object-select", crate::ui::tone::success()),
            _ => ("software-update-available", accent),
        };
        let title: String = match state {
            "checking" => crate::i18n::tr("Recherche des mises à jour…").into(),
            "running" => crate::i18n::tr("Mise à jour en cours…").into(),
            "failed" => crate::i18n::tr("La dernière mise à jour a échoué").into(),
            _ if total == 0 => crate::i18n::tr("Le système est à jour").into(),
            _ => crate::i18n::tr("Paquets à mettre à jour").into(),
        };
        // Rien à faire : le dire en grand, au milieu.
        let calm = total == 0 && !busy && state != "failed";
        let (badge, glyph) = if calm {
            (176.0 * u, 96.0 * u)
        } else {
            (88.0 * u, 48.0 * u)
        };
        let mark = container(
            crate::ui::icons::glyph(icon, glyph, tint).unwrap_or_else(|| Space::new().into()),
        )
        .center_x(badge)
        .center_y(badge)
        .style(move |_| container::Style {
            background: Some(fx::alpha(tint, 0.2).into()),
            border: Border::default().rounded(badge / 2.0),
            ..Default::default()
        });
        let title = text(title)
            .size(pen.px(if calm { 38.0 } else { 32.0 }))
            .font(pen.strong())
            .color(fg);
        let mut col = if calm {
            column![mark, title.align_x(Alignment::Center)].align_x(Alignment::Center)
        } else {
            column![
                row![mark, title.width(Length::Fill)]
                    .spacing(20.0 * u)
                    .align_y(Alignment::Center)
            ]
        }
        .spacing(18.0 * u);

        match (state, s) {
            ("running", Some(s)) => {
                if let Some(p) = s.progress {
                    col = col.push(pen.figure(
                        (f64::from(p), p.to_string(), "%".into()),
                        104.0,
                        40.0,
                        116.0 * u,
                    ));
                }
                // Avancée pas encore connue : la barre va et vient au lieu de
                // rester à zéro.
                col = col.push(
                    wonderful_iced::progress(s.progress.map(|p| f32::from(p) / 100.0))
                        .thickness((16.0 * u).max(6.0))
                        .color(accent)
                        .track(fx::alpha(fg, 0.15)),
                );
                let phase = match s.phase.as_str() {
                    "download" => "téléchargement",
                    "check" => "vérifications",
                    "install" => "installation",
                    "hooks" => "finalisation",
                    _ => "préparation",
                };
                col = col.push(pen.text(
                    format!("{} · {}", s.step, crate::i18n::tr(phase)),
                    22.0,
                    pen.dim,
                ));
                if let Some(c) = &s.current {
                    col = col.push(pen.text(c.clone(), 22.0, fg));
                }
            }
            ("checking", _) => {
                col = col.push(
                    wonderful_iced::progress(None::<f32>)
                        .thickness((16.0 * u).max(6.0))
                        .color(accent)
                        .track(fx::alpha(fg, 0.15)),
                );
            }
            _ if total > 0 => {
                col = col.push(pen.figure(
                    (total as f64, total.to_string(), String::new()),
                    104.0,
                    40.0,
                    116.0 * u,
                ));
                // Le compte par source est aussi dans la liste : il s'efface d'une
                // carte trop basse pour le montrer sans défiler.
                let shown: Vec<_> = sources.iter().filter(|s| !s.1.is_empty()).collect();
                let keys = (104.0 * u).max(target) + (88.0 * u).max(target) + 2.0 * gap;
                let lines = (330.0 + 45.0 * shown.len() as f32) * u;
                let shown = if size.height >= keys + lines {
                    shown
                } else {
                    Vec::new()
                };
                for (name, packages) in shown {
                    col = col.push(row![
                        pen.text(name.clone(), 22.0, pen.dim),
                        Space::new().width(Length::Fill),
                        pen.text(packages.len().to_string(), 22.0, fg)
                            .font(pen.strong()),
                    ]);
                }
            }
            _ => {}
        }
        if let Some(t) = s
            .filter(|s| s.checked > 0 && !busy)
            .and_then(|s| chrono::DateTime::from_timestamp(s.checked as i64, 0))
        {
            col = col.push(pen.text(
                crate::tr!(
                    "Dernière recherche : {t}",
                    t = t
                        .with_timezone(&chrono::Local)
                        .format("%d/%m %H:%M")
                        .to_string()
                ),
                20.0,
                pen.dim,
            ));
        }

        let key = |icon: &'static str, label: &'static str, arg: &'static str, main: bool| {
            let h = (if main { 104.0 } else { 88.0 } * u).max(target);
            self.panorama_wide_key(
                move |ink| {
                    row![
                        crate::ui::icons::glyph(icon, 36.0 * u, ink)
                            .unwrap_or_else(|| Space::new().into()),
                        pen.text(crate::i18n::tr(label), if main { 26.0 } else { 22.0 }, ink),
                    ]
                    .spacing(14.0 * u)
                    .align_y(Alignment::Center)
                    .into()
                },
                (Length::Fill, h.into()),
                main,
                wrap(PMsg::UpdatesRun(arg)),
            )
        };
        // Une recherche ou une mise à jour en route : rien à lancer.
        let mut keys = column![].spacing(gap);
        if !busy {
            if total > 0 {
                keys = keys.push(key(
                    "software-update-available",
                    "Mettre à jour",
                    "--upgrade",
                    true,
                ));
            }
            let mut line = row![key("view-refresh", "Rechercher", "--refresh", false)].spacing(gap);
            if state == "failed" {
                line = line.push(key(
                    "dialog-information",
                    "Voir le détail",
                    "--report",
                    false,
                ));
            }
            keys = keys.push(line);
        }
        // Seul sur toute la zone : au milieu, sans s'étirer d'un bord à l'autre.
        let inner = (size.width - 48.0 * u).min(660.0 * u);
        self.panorama_perf_panel(
            container(
                column![
                    if calm {
                        Element::from(
                            container(col.width(Length::Fill))
                                .height(Length::Fill)
                                .center_y(Length::Fill),
                        )
                    } else {
                        scrollable(col.width(Length::Fill))
                            .height(Length::Fill)
                            .into()
                    },
                    keys
                ]
                .spacing(gap)
                .width(inner),
            )
            .center_x(Length::Fill)
            .into(),
            size,
            24.0 * u,
            None,
        )
    }

    /// Les paquets en colonnes : en attente (par source), sinon les derniers
    /// mis à jour (par jour).
    fn panorama_updates_list<'a>(
        &'a self,
        size: Size,
        pending: bool,
        pen: Pen,
    ) -> Element<'a, Msg> {
        let (_, fg, accent) = self.panorama_palette();
        let gap = self.cfg.general.panorama.design.gap;
        let u = pen.u;
        let s = self.panorama.updates.as_ref();
        let groups: &[(String, Vec<String>)] = s
            .map(|s| if pending { &s.sources } else { &s.recent })
            .map(Vec::as_slice)
            .unwrap_or_default();
        let current = s
            .filter(|s| s.state == "running")
            .and_then(|s| s.current.as_deref())
            .unwrap_or_default();
        let pad = 24.0 * u;
        let cols = list_columns(size.width - 2.0 * pad, u);
        let cell = |p: &str| -> Element<'a, Msg> {
            let (name, versions) = package(p);
            let on = !current.is_empty() && current.split_whitespace().next() == Some(&name);
            let mut lines = column![pen.text(name, 21.0, fg)].spacing(2.0 * u);
            if !versions.is_empty() {
                lines = lines.push(pen.text(versions, 16.0, pen.dim));
            }
            container(lines)
                .width(Length::FillPortion(1))
                .height(LINE * u)
                .center_y(LINE * u)
                .padding([0.0, 16.0 * u])
                .clip(true)
                .style(move |_| container::Style {
                    background: Some(
                        fx::alpha(if on { accent } else { fg }, if on { 0.4 } else { 0.06 }).into(),
                    ),
                    border: Border::default().rounded(12.0 * u),
                    ..Default::default()
                })
                .into()
        };
        let mut list = column![].spacing(8.0 * u);
        for (name, packages) in groups.iter().filter(|g| !g.1.is_empty()) {
            list = list.push(
                container(
                    row![
                        pen.text(name.clone(), 22.0, fg).font(pen.strong()),
                        pen.text(packages.len().to_string(), 22.0, pen.dim),
                    ]
                    .spacing(12.0 * u),
                )
                .center_y(HEAD * u),
            );
            for chunk in packages.chunks(cols) {
                let mut line = row![].spacing(8.0 * u);
                for p in chunk {
                    line = line.push(cell(p));
                }
                for _ in chunk.len()..cols {
                    line = line.push(Space::new().width(Length::FillPortion(1)));
                }
                list = list.push(line);
            }
        }
        let title = crate::i18n::tr(if pending {
            "En attente"
        } else {
            "Dernières mises à jour"
        });
        self.panorama_perf_panel(
            column![
                pen.title(title.to_string(), accent),
                drag::drag_scroll(
                    scrollable(list.padding(iced::Padding::ZERO.right(14.0)))
                        .width(Length::Fill)
                        .height(Length::Fill)
                        .direction(scrollable::Direction::Vertical(
                            scrollable::Scrollbar::new()
                                .width(4)
                                .scroller_width(4)
                                .spacing(4),
                        )),
                ),
            ]
            .spacing(gap)
            .into(),
            size,
            pad,
            None,
        )
    }
}

/// Mises à jour d'exemple des rendus de contrôle.
pub fn demo(scene: &str) -> Snapshot {
    let list = |l: &[&str]| l.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    let mut s = Snapshot {
        state: "idle".into(),
        checked: 1_798_730_000,
        recent: vec![
            (
                "30/12".into(),
                list(&[
                    "mesa 1:26.3.1-1 -> 1:26.3.2-1",
                    "linux 7.3.10.arch1-1 -> 7.3.11.arch1-2",
                    "firefox 151.0-1 -> 151.0.1-1",
                    "sqlite 3.55.0-1 -> 3.55.1-1",
                    "pipewire 1:1.8.1-1 -> 1:1.8.2-1",
                ]),
            ),
            (
                "28/12".into(),
                list(&[
                    "rust 1:1.97.0-1 -> 1:1.97.1-1",
                    "openssl 3.7.0-1 -> 3.7.1-1",
                    "git 2.56.0-1 -> 2.56.1-1",
                    "systemd 262.1-1 -> 262.2-1",
                ]),
            ),
        ],
        ..Default::default()
    };
    if scene != "panorama-a-jour" {
        s.sources = vec![
            (
                "pacman".into(),
                list(&[
                    "chromium 150.0.7500.1-1 -> 150.0.7500.9-1",
                    "curl 8.22.0-1 -> 8.22.1-1",
                    "ffmpeg 2:9.0-3 -> 2:9.0.1-1",
                    "glib2 2.90.1-1 -> 2.90.2-1",
                    "harfbuzz 13.1.0-1 -> 13.2.0-1",
                    "libreoffice-fresh 27.2.0-1 -> 27.2.1-1",
                    "networkmanager 1.60.0-1 -> 1.60.2-1",
                    "wireplumber 0.6.1-1 -> 0.6.2-1",
                ]),
            ),
            (
                "AUR".into(),
                list(&[
                    "spotify 1:1.3.0-1 -> 1:1.3.2-1",
                    "brave-bin 1:1.99-1 -> 1:2.0-1",
                ]),
            ),
            ("Flatpak".into(), list(&["org.gimp.GIMP"])),
        ];
        s.total = 11;
    }
    if scene == "panorama-maj" {
        s.state = "running".into();
        s.progress = Some(42);
        s.step = "pacman".into();
        s.phase = "install".into();
        s.current = Some("ffmpeg".into());
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colonnes_de_la_liste() {
        assert_eq!(list_columns(1200.0, 0.94), 3);
        assert_eq!(list_columns(660.0, 1.0), 1);
        assert_eq!(list_columns(800.0, 1.0), 2);
        assert_eq!(list_columns(100.0, 1.0), 1);
    }

    #[test]
    fn nom_et_versions() {
        assert_eq!(
            package("curl 8.22.0-1 -> 8.22.1-1"),
            ("curl".into(), "8.22.0-1 → 8.22.1-1".into())
        );
        assert_eq!(
            package("org.gimp.GIMP"),
            ("org.gimp.GIMP".into(), String::new())
        );
    }
}
