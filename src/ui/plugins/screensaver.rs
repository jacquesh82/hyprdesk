//! Paquet intégré « Économiseur d'écran » : le volet des Réglages Système
//! de macOS, annoncé vide — le contenu arrive dans une version future.
//!
//! Contrat d'un paquet de réglages : voir `docs/PLUGINS.md`.

use iced::Element;

use super::super::{App, Msg as UiMsg};
use super::PluginInfo;

pub const INFO: PluginInfo = PluginInfo {
    id: "screensaver",
    label: "Économiseur d'écran",
    icon: "hyprdesk-screensaver",
    summary: "Écran de veille au repos : fonds animés, horloge, photos, à venir.",
    builtin: true,
};

impl App {
    pub(in crate::ui) fn screensaver_page(&self) -> Element<'_, UiMsg> {
        super::a_venir(
            self,
            &[
                "Fonds animés et photos au repos.",
                "L'horloge de veille.",
                "Le départ à l'inactivité (la veille est déjà réglée dans Verrouillage).",
            ],
        )
    }
}
