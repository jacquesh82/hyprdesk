//! Paquet intégré « Fenêtres » (MLG-141) : style (profil de fenêtres, voir
//! `style`), espacement et bordures des
//! fenêtres, règles de fenêtres, groupes à onglets. Les options passent par
//! le registre `crate::hyprset` et le rendu unique `ui::hyprset` ; elles sont
//! écrites dans `appearance.lua` et `rules.lua` (`crate::genfiles`).
//!
//! Contrat d'un paquet de réglages : voir `docs/PLUGINS.md`.

pub mod assistant;
mod gestes;
pub mod style;

use iced::Element;

use super::super::{App, Msg as UiMsg};
use super::PluginInfo;
use crate::i18n::text;

pub const INFO: PluginInfo = PluginInfo {
    id: "windows",
    label: "Fenêtres",
    icon: "preferences-system-windows",
    summary: "Style Hyprland, Windows 11 ou macOS, espacement et bordures des fenêtres, règles par application, groupes à onglets.",
    builtin: true,
};

pub const TABS: &[super::SubTab] = &[
    ("style", "Style"),
    ("apparence", "Apparence"),
    ("comportement", "Comportement"),
    ("regles", "Règles"),
    ("groupes", "Groupes"),
];

impl App {
    pub(in crate::ui) fn windows_page(&self) -> Element<'_, UiMsg> {
        let dim = self.ink().dim;
        if self.on_subtab(INFO.id, "style") {
            return self.window_style_page();
        }
        if self.on_subtab(INFO.id, "regles") {
            return self.rules_page();
        }
        if self.on_subtab(INFO.id, "comportement") {
            return self.hyprset_tab("comportement-fenetres");
        }
        if self.on_subtab(INFO.id, "groupes") {
            return iced::widget::column![
                text(
                    "Un groupe range plusieurs fenêtres sous des onglets, à la place d'une \
                     seule (raccourcis de groupe : Réglages → Raccourcis)."
                )
                .font(self.font)
                .size(crate::ui::tokens::ts(12.0))
                .color(dim),
                self.hyprset_tab("groupes"),
            ]
            .spacing(14)
            .into();
        }
        iced::widget::column![
            text(
                "Écrits dans appearance.lua, chargé par hyprland.lua ; une valeur non réglée \
                 ici dit d'où elle vient."
            )
            .font(self.font)
            .size(crate::ui::tokens::ts(12.0))
            .color(dim),
            self.theme_borders_field(),
            self.hyprset_tab("fenetres"),
            self.hyprset_folded("fenetres-details"),
        ]
        .spacing(14)
        .into()
    }
}
