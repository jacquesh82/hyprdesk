//! Ancrage d'une fenêtre glissée par sa barre de titre (MLG-634).
//!
//! Hyprland déplace la fenêtre ; Hyprbars, complété par hyprdesk, annonce le
//! début et la fin du glissé (`hyprbars_build`). Entre les deux, le pointeur
//! est demandé à Hyprland à chaque trame : contre un bord, la zone où la
//! fenêtre se posera s'éclaire. Au relâchement, l'acteur des fenêtres la pose.

use std::time::{Duration, Instant};

use iced::widget::{Space, container, pin};
use iced::window::Id;
use iced::{Border, Element, Length, Task};
use iced_layershell::reexport::{
    Anchor as LsAnchor, KeyboardInteractivity, Layer, NewLayerShellSettings, OutputOption,
};

use crate::hypr::{Rect, TitleDrag};
use crate::ui::{App, Msg, color};
use crate::window_snap::{self, Zone};

/// Apparition de la zone.
const FADE: Duration = Duration::from_millis(120);
/// Garde-fou : un glissé dont la fin n'est jamais venue (plugin déchargé).
const LOST: Duration = Duration::from_secs(60);
/// Écart entre la zone dessinée et ses bords.
const INSET: i32 = 6;

/// Zone visée : où, dans quelle zone utile, sur quel écran.
#[derive(Debug, Clone, PartialEq)]
struct Target {
    zone: Zone,
    area: Rect,
    monitor: String,
}

/// Fenêtre glissée par sa barre de titre.
#[derive(Debug, Clone)]
pub(in crate::ui) struct SnapDrag {
    target: Option<Target>,
    /// Début de l'apparition de la zone visée.
    shown: Instant,
    /// Surface de l'aperçu et son écran.
    surface: Option<(Id, String)>,
    since: Instant,
}

impl App {
    /// Écrans affichés en plein bureau : workspace, écran entier, zone utile.
    pub(in crate::ui) fn full_desks(&self) -> Vec<(&crate::hypr::Monitor, Rect, Rect)> {
        self.monitors
            .iter()
            .filter(|m| {
                matches!(self.applied.get(&m.name), Some((crate::ui::DesktopMode::FullDesktop, ws)) if *ws == m.workspace)
            })
            .map(|m| {
                let (l, t, r, b) = m.reserved;
                let screen = (m.x as i32, m.y as i32, m.width as i32, m.height as i32);
                let area = (
                    (m.x + l) as i32,
                    (m.y + t) as i32,
                    (m.width as f32 - l - r) as i32,
                    (m.height as f32 - t - b) as i32,
                );
                (m, screen, area)
            })
            .collect()
    }

    fn snap_target(&self, at: (i32, i32)) -> Option<Target> {
        self.full_desks().into_iter().find_map(|(m, screen, area)| {
            window_snap::zone_at(at, screen, area).map(|zone| Target {
                zone,
                area,
                monitor: m.name.clone(),
            })
        })
    }

    /// Début ou fin du glissé, annoncé par Hyprbars.
    pub(in crate::ui) fn title_drag(&mut self, d: TitleDrag) -> Task<Msg> {
        let close = self.snap_drag_end();
        if d.dropped {
            let target = self
                .snap_edges()
                .then(|| self.snap_target(d.at))
                .flatten()
                .map(|t| (t.zone, t.area));
            return Task::batch([
                close,
                Self::window_result(self.windows.drop_at(crate::windows::Dropped {
                    address: d.address,
                    target,
                    title: self.title_bars(),
                    bare: self.cfg.general.hyprbars_exclude.clone(),
                })),
            ]);
        }
        if self.full_desks().is_empty() {
            return close;
        }
        if self.snap_edges() {
            let now = Instant::now();
            self.snap_drag = Some(SnapDrag {
                target: None,
                shown: now,
                surface: None,
                since: now,
            });
        }
        Task::batch([
            close,
            Self::window_result(self.windows.grab(d.address, d.at)),
        ])
    }

    /// Bords du style en service (réglage « Bords »).
    fn snap_edges(&self) -> bool {
        crate::window_profile::prefs(&self.cfg).edges
    }

    fn snap_drag_end(&mut self) -> Task<Msg> {
        match self.snap_drag.take().and_then(|s| s.surface) {
            Some((id, _)) => iced::window::close(id),
            None => Task::none(),
        }
    }

    /// Trame : le pointeur est redemandé à Hyprland.
    pub(in crate::ui) fn snap_drag_tick(&mut self) -> Task<Msg> {
        match &self.snap_drag {
            None => Task::none(),
            Some(s) if s.since.elapsed() > LOST => self.snap_drag_end(),
            Some(_) => Task::perform(
                async {
                    tokio::task::spawn_blocking(crate::hypr::cursor_pos)
                        .await
                        .ok()
                        .flatten()
                },
                Msg::SnapDragAt,
            ),
        }
    }

    /// Surface à redessiner pour ce relevé, s'il change quelque chose.
    pub(in crate::ui) fn snap_drag_damage(&self, at: Option<(f32, f32)>) -> Option<Id> {
        let s = self.snap_drag.as_ref()?;
        let (id, _) = s.surface.as_ref()?;
        let (x, y) = at?;
        let fading = s.target.is_some() && s.shown.elapsed() < FADE * 2;
        (fading || self.snap_target((x as i32, y as i32)) != s.target).then_some(*id)
    }

    pub(in crate::ui) fn snap_drag_at(&mut self, at: Option<(f32, f32)>) -> Task<Msg> {
        let Some((x, y)) = at else {
            return Task::none();
        };
        let target = self.snap_target((x as i32, y as i32));
        let Some(s) = self.snap_drag.as_mut() else {
            return Task::none();
        };
        if s.target == target {
            return Task::none();
        }
        s.target = target;
        s.shown = Instant::now();
        // La surface ne s'ouvre qu'au premier bord touché, puis reste jusqu'au
        // relâchement ou au changement d'écran.
        let Some(monitor) = s.target.as_ref().map(|t| t.monitor.clone()) else {
            return Task::none();
        };
        if s.surface.as_ref().is_some_and(|(_, m)| *m == monitor) {
            return Task::none();
        }
        let close = match s.surface.take() {
            Some((old, _)) => iced::window::close(old),
            None => Task::none(),
        };
        let id = Id::unique();
        s.surface = Some((id, monitor.clone()));
        Task::batch([
            close,
            Task::done(Msg::NewLayerShell {
                settings: NewLayerShellSettings {
                    size: Some((0, 0)),
                    layer: Layer::Overlay,
                    anchor: LsAnchor::Top | LsAnchor::Bottom | LsAnchor::Left | LsAnchor::Right,
                    exclusive_zone: Some(-1),
                    keyboard_interactivity: KeyboardInteractivity::None,
                    output_option: OutputOption::OutputName(monitor),
                    events_transparent: true,
                    namespace: Some("hyprdesk-snap".into()),
                    ..Default::default()
                },
                id,
            }),
        ])
    }

    pub(in crate::ui) fn is_snap_preview(&self, id: Id) -> bool {
        self.snap_drag
            .as_ref()
            .and_then(|s| s.surface.as_ref())
            .is_some_and(|(s, _)| *s == id)
    }

    /// La zone visée, en accent translucide.
    pub(in crate::ui) fn view_snap_preview(&self) -> Element<'_, Msg> {
        let empty = || Space::new().width(Length::Fill).height(Length::Fill).into();
        let Some(s) = &self.snap_drag else {
            return empty();
        };
        let (Some(t), Some((_, name))) = (&s.target, &s.surface) else {
            return empty();
        };
        let Some(m) = self.monitors.iter().find(|m| &m.name == name) else {
            return empty();
        };
        let k = if self.cfg.general.reduced_motion {
            1.0
        } else {
            (s.shown.elapsed().as_secs_f32() / FADE.as_secs_f32()).min(1.0)
        };
        let (x, y, w, h) = window_snap::cell(t.zone, t.area);
        let accent = self.cfg.general.theme.accent;
        let (fill, line) = (color(accent, 0.22 * k), color(accent, 0.75 * k));
        pin(
            container(Space::new().width(Length::Fill).height(Length::Fill))
                .width((w - 2 * INSET) as f32)
                .height((h - 2 * INSET) as f32)
                .style(move |_| container::Style {
                    background: Some(fill.into()),
                    border: Border::default().rounded(12).width(2).color(line),
                    ..Default::default()
                }),
        )
        .x((x + INSET) as f32 - m.x)
        .y((y + INSET) as f32 - m.y)
        .into()
    }
}
