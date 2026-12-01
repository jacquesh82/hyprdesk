//! Économiseur d'écran : aperçu des scènes HyprScene intégrées.
use crate::i18n::text;
use iced::widget::{button, column, row};
use iced::{Element, Task};

use super::super::panel::PanelMsg;
use super::super::{App, Msg as UiMsg};
use super::{PluginInfo, PluginMsg};

pub const INFO: PluginInfo = PluginInfo {
    id: "screensaver",
    label: "Économiseur d'écran",
    icon: "hyprdesk-screensaver",
    summary: "Scènes animées HyprDream et HyprFlow.",
    builtin: true,
};

const BIN: &str = "hyprdesk-screensaver";

#[derive(Debug, Clone)]
pub enum Msg {
    Preview(&'static str, bool),
    Stop,
}

fn wrap(m: Msg) -> UiMsg {
    UiMsg::Panel(PanelMsg::Plugin(PluginMsg::Screensaver(m)))
}

impl App {
    pub(in crate::ui) fn screensaver_page(&self) -> Element<'_, UiMsg> {
        let available = crate::companion::path(BIN).is_some();
        let mut dream = button(text("Aperçu HyprDream"));
        let mut flow = button(text("Aperçu HyprFlow"));
        let mut reduced = button(text("Mouvement réduit"));
        let mut stop = button(text("Arrêter"));
        if available {
            dream = dream.on_press(wrap(Msg::Preview("hyprdream", false)));
            flow = flow.on_press(wrap(Msg::Preview("hyprflow", false)));
            reduced = reduced.on_press(wrap(Msg::Preview("hyprdream", true)));
            stop = stop.on_press(wrap(Msg::Stop));
        }
        let status = if available {
            "Moteur HyprScene disponible."
        } else {
            "Le binaire hyprdesk-screensaver doit être installé à côté de hyprdesk."
        };
        column![
            text("HyprScene Engine").size(24),
            text(status),
            text("HyprDream").size(18),
            text("Une ville vivante, la pluie et un personnage aux cheveux turquoise."),
            dream,
            text("HyprFlow").size(18),
            text("Rubans et particules lumineuses aux mouvements lents."),
            flow,
            row![reduced, stop].spacing(8),
            text("L'aperçu se ferme à la reprise de l'activité. Il ne verrouille pas la session."),
            text("Le délai automatique reste à configurer dans hypridle."),
        ]
        .spacing(14)
        .into()
    }

    pub(in crate::ui) fn screensaver_update(&mut self, msg: Msg) -> Task<UiMsg> {
        let Some(bin) = crate::companion::path(BIN) else {
            return Task::none();
        };
        let mut cmd = std::process::Command::new(bin);
        match msg {
            Msg::Preview(scene, reduced) => {
                cmd.args(["run", scene]);
                if reduced {
                    cmd.arg("--reduced-motion");
                }
            }
            Msg::Stop => {
                cmd.arg("stop");
            }
        }
        cmd.stdin(std::process::Stdio::null());
        // Récolter le processus après sa fermeture sans bloquer l'interface.
        match cmd.spawn() {
            Ok(mut child) => {
                std::thread::spawn(move || {
                    let _ = child.wait();
                });
            }
            Err(e) => tracing::warn!("HyprScene: {e}"),
        }
        Task::none()
    }
}
