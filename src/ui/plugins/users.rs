//! Paquet intégré « Utilisateurs et groupes » : le volet des Réglages
//! Système de macOS, annoncé vide — le contenu arrive dans une version
//! future.
//!
//! Le nom complet et l'avatar d'un compte se lisent par le service du cœur
//! `crate::compte` (AccountsService s'il tourne, passwd, `~/.face`), celui
//! de la carte du portail Account (MLG-426) et de l'écran de verrouillage.
//!
//! Contrat d'un paquet de réglages : voir `docs/PLUGINS.md`.

use iced::Element;

use super::super::{App, Msg as UiMsg};
use super::PluginInfo;

pub const INFO: PluginInfo = PluginInfo {
    id: "users",
    label: "Utilisateurs et groupes",
    icon: "hyprdesk-users",
    summary: "Comptes de la machine : création, groupes, session invité, à venir.",
    builtin: true,
};

impl App {
    pub(in crate::ui) fn users_page(&self) -> Element<'_, UiMsg> {
        super::a_venir(
            self,
            &[
                "Les comptes et les groupes de la machine.",
                "L'ouverture de session automatique.",
                "L'avatar et le mot de passe de chaque compte.",
            ],
        )
    }
}
