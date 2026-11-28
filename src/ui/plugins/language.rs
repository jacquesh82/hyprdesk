//! Paquet intégré « Langue et région » : le réglage de Général des Réglages
//! Système de macOS, annoncé vide — le contenu arrive dans une version
//! future.
//!
//! Contrat d'un paquet de réglages : voir `docs/PLUGINS.md`.

use iced::Element;

use super::super::{App, Msg as UiMsg};
use super::PluginInfo;

pub const INFO: PluginInfo = PluginInfo {
    id: "language",
    label: "Langue et région",
    icon: "preferences-desktop-locale",
    summary: "Langues des applications et formats régionaux, à venir.",
    builtin: true,
};

impl App {
    pub(in crate::ui) fn language_page(&self) -> Element<'_, UiMsg> {
        super::a_venir(
            self,
            &[
                "La langue de l'interface, déjà réglée dans Bureau.",
                "Les formats de date, de nombre et de monnaie.",
                "Le premier jour de la semaine, les 24 heures.",
            ],
        )
    }
}
