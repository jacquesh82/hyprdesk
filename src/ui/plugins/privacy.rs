//! Paquet intégré « Confidentialité et sécurité » : le volet des Réglages
//! Système de macOS, annoncé vide — le contenu arrive dans une version
//! future.
//!
//! Contrat d'un paquet de réglages : voir `docs/PLUGINS.md`.

use iced::Element;

use super::super::{App, Msg as UiMsg};
use super::PluginInfo;

pub const INFO: PluginInfo = PluginInfo {
    id: "privacy",
    label: "Confidentialité et sécurité",
    icon: "hyprdesk-privacy",
    summary: "Permissions des applications et sécurité de la session, à venir.",
    builtin: true,
};

impl App {
    pub(in crate::ui) fn privacy_page(&self) -> Element<'_, UiMsg> {
        super::a_venir(
            self,
            &[
                "Caméra, micro et capture d'écran : ce que chaque application peut demander.",
                "L'état du pare-feu et du chiffrement du disque.",
                "Les autorisations d'administration de la session (polkit).",
            ],
        )
    }
}
