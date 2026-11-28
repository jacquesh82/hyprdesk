//! Paquet intégré « Concentration » : le volet des Réglages Système de
//! macOS, annoncé vide — le contenu arrive dans une version future.
//!
//! Contrat d'un paquet de réglages : voir `docs/PLUGINS.md`.

use iced::Element;

use super::super::{App, Msg as UiMsg};
use super::PluginInfo;

pub const INFO: PluginInfo = PluginInfo {
    id: "focus",
    label: "Concentration",
    icon: "weather-clear-night",
    summary: "Modes Concentration : ne pas déranger par contexte, à venir.",
    builtin: true,
};

impl App {
    pub(in crate::ui) fn focus_page(&self) -> Element<'_, UiMsg> {
        super::a_venir(
            self,
            &[
                "Le « Ne pas déranger » du centre de notifications, déjà en place.",
                "Des modes nommés (travail, nuit…), avec les applications autorisées de chacun.",
                "L'activation à heures fixes ou à la demande.",
            ],
        )
    }
}
