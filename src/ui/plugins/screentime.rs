//! Paquet intégré « Temps d'écran » : le volet des Réglages Système de
//! macOS, annoncé vide — le contenu arrive dans une version future.
//!
//! Contrat d'un paquet de réglages : voir `docs/PLUGINS.md`.

use iced::Element;

use super::super::{App, Msg as UiMsg};
use super::PluginInfo;

pub const INFO: PluginInfo = PluginInfo {
    id: "screentime",
    label: "Temps d'écran",
    icon: "hyprdesk-screen-time",
    summary: "Temps passé par application et rappels de pause, à venir.",
    builtin: true,
};

impl App {
    pub(in crate::ui) fn screentime_page(&self) -> Element<'_, UiMsg> {
        super::a_venir(
            self,
            &[
                "Le temps passé dans chaque application.",
                "Des limites et des rappels de pause.",
                "Le récapitulatif du jour, dans le Panorama.",
            ],
        )
    }
}
