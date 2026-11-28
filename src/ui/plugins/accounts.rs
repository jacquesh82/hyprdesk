//! Paquet intégré « Comptes Internet » : le volet des Réglages Système de
//! macOS, annoncé vide — le contenu arrive dans une version future.
//!
//! Contrat d'un paquet de réglages : voir `docs/PLUGINS.md`.

use iced::Element;

use super::super::{App, Msg as UiMsg};
use super::PluginInfo;

pub const INFO: PluginInfo = PluginInfo {
    id: "accounts",
    label: "Comptes Internet",
    icon: "hyprdesk-internet-accounts",
    summary: "Courriel, agendas et contacts des comptes en ligne, à venir.",
    builtin: true,
};

impl App {
    pub(in crate::ui) fn accounts_page(&self) -> Element<'_, UiMsg> {
        super::a_venir(
            self,
            &[
                "Les comptes Google, Microsoft et Nextcloud.",
                "Les agendas et les contacts dans le Panorama.",
                "Le courriel, laissé aux applications du système.",
            ],
        )
    }
}
