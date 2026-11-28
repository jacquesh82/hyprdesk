//! Paquet intégré « Imprimantes et scanners » : le volet des Réglages
//! Système de macOS, annoncé vide — le contenu arrive dans une version
//! future.
//!
//! Contrat d'un paquet de réglages : voir `docs/PLUGINS.md`.

use iced::Element;

use super::super::{App, Msg as UiMsg};
use super::PluginInfo;

pub const INFO: PluginInfo = PluginInfo {
    id: "printers",
    label: "Imprimantes et scanners",
    icon: "printer",
    summary: "Imprimantes et scanners par CUPS : ajout, files d'attente, à venir.",
    builtin: true,
};

impl App {
    pub(in crate::ui) fn printers_page(&self) -> Element<'_, UiMsg> {
        super::a_venir(
            self,
            &[
                "L'ajout d'une imprimante ou d'un scanner.",
                "Les files d'attente et les travaux.",
                "Les niveaux d'encre et les options de chaque imprimante.",
            ],
        )
    }
}
