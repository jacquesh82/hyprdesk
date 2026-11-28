//! Paquet intégré « Stockage » : le réglage de Général des Réglages Système
//! de macOS, annoncé vide — le contenu arrive dans une version future.
//!
//! Contrat d'un paquet de réglages : voir `docs/PLUGINS.md`.

use iced::Element;

use super::super::{App, Msg as UiMsg};
use super::PluginInfo;

pub const INFO: PluginInfo = PluginInfo {
    id: "storage",
    label: "Stockage",
    icon: "drive-harddisk",
    summary: "Ce qui prend la place sur les disques, à venir.",
    builtin: true,
};

impl App {
    pub(in crate::ui) fn storage_page(&self) -> Element<'_, UiMsg> {
        super::a_venir(
            self,
            &[
                "L'usage par dossier et par type de fichiers.",
                "Les caches et la corbeille, à nettoyer d'un clic.",
                "L'espace libre de chaque disque, dans le Panorama.",
            ],
        )
    }
}
