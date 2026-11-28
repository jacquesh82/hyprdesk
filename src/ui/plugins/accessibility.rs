//! Paquet intégré « Accessibilité » : le volet des Réglages Système de
//! macOS, annoncé vide — le contenu arrive dans une version future. Les
//! fondations existent déjà (pont AT-SPI, accès clavier complet) ; le volet
//! les rassemblera au même endroit.
//!
//! Contrat d'un paquet de réglages : voir `docs/PLUGINS.md`.

use iced::Element;

use super::super::{App, Msg as UiMsg};
use super::PluginInfo;

pub const INFO: PluginInfo = PluginInfo {
    id: "accessibility",
    label: "Accessibilité",
    icon: "preferences-desktop-accessibility",
    summary: "Tout l'accessible au même endroit : lecture d'écran, clavier, à venir.",
    builtin: true,
};

impl App {
    pub(in crate::ui) fn accessibility_page(&self) -> Element<'_, UiMsg> {
        super::a_venir(
            self,
            &[
                "Le lecteur d'écran (le pont AT-SPI existe déjà).",
                "L'accès complet au clavier (le raccourci est déjà actif).",
                "Contraste, transparence et mouvement réduits, regroupés depuis Thème.",
            ],
        )
    }
}
